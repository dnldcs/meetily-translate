//! Spanish-to-English views of saved text. Native jobs never invoke cloud-capable summary providers.
mod engine;
mod storage;
mod summary;
#[cfg(test)]
mod tests;

use crate::state::AppState;
use engine::Engine;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::{collections::HashMap, sync::Arc, time::Duration};
use storage::{db_error, Source};
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Transcript,
    Summary,
    Both,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Transcript => "transcript",
            Self::Summary => "summary",
            Self::Both => "both",
        }
    }
}

#[derive(Serialize, Deserialize, Default, Debug)]
struct Row {
    id: String,
    es: String,
    en: String,
    seconds: Option<f64>,
    speaker: Option<String>,
    review: bool,
}
#[derive(Serialize)]
struct Document {
    stale: bool,
    review: bool,
    rows: Vec<Row>,
}
impl Document {
    fn new(rows: Vec<Row>, stale: bool) -> Self {
        Self {
            stale,
            review: rows.iter().any(|r| r.review),
            rows,
        }
    }
}
#[derive(Serialize, Clone)]
pub(crate) struct Job {
    status: &'static str,
    done: usize,
    total: usize,
    message: String,
    kind: Kind,
    #[serde(skip)]
    cancel: CancellationToken,
}
impl Job {
    fn active(&self) -> bool {
        matches!(self.status, "running" | "paused")
    }
}
#[derive(Default, Clone)]
pub(crate) struct Jobs(Arc<Mutex<HashMap<String, Job>>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    transcript: Option<Document>,
    summary: Option<Document>,
    has_summary: bool,
    summary_error: Option<String>,
    summary_is_english: bool,
    job: Option<Job>,
}

#[tauri::command]
pub(crate) async fn translation_status(
    jobs: State<'_, Jobs>,
    meeting_id: String,
) -> Result<Option<Job>, String> {
    Ok(jobs.0.lock().await.get(&meeting_id).cloned())
}

async fn read(pool: &SqlitePool, jobs: &Jobs, id: &str) -> Result<View, String> {
    // Read the job first so a concurrent publication can only cause one extra poll.
    let job = jobs.0.lock().await.get(id).cloned();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let t = storage::source(&mut tx, id, Kind::Transcript).await?;
    let transcript = storage::published(&mut tx, id, Kind::Transcript, t.as_ref()).await?;
    // A malformed older summary must not keep a usable transcript from opening.
    // Only offer generation after a positive check that the summary is absent.
    let (s, summary_error) = match storage::source(&mut tx, id, Kind::Summary).await {
        Ok(source) => (source, None),
        Err(error) => (None, Some(error)),
    };
    let has_summary = s.is_some() || summary_error.is_some();
    let summary_is_english = s
        .as_ref()
        .and_then(|s| s.summary.as_ref())
        .is_some_and(|s| s.is_english());
    let summary = if summary_is_english {
        let mut rows = s.unwrap().rows;
        for row in &mut rows {
            row.en = row.es.clone();
        }
        Some(Document::new(rows, false))
    } else {
        storage::published(&mut tx, id, Kind::Summary, s.as_ref()).await?
    };
    tx.commit().await.map_err(db_error)?;
    Ok(View {
        transcript,
        summary,
        has_summary,
        summary_error,
        summary_is_english,
        job,
    })
}

#[tauri::command]
pub(crate) async fn translation_read(
    state: State<'_, AppState>,
    jobs: State<'_, Jobs>,
    meeting_id: String,
) -> Result<View, String> {
    read(state.db_manager.pool(), &jobs, &meeting_id).await
}

#[tauri::command]
pub(crate) async fn translation_cancel(
    jobs: State<'_, Jobs>,
    meeting_id: String,
) -> Result<(), String> {
    if let Some(j) = jobs.0.lock().await.get(&meeting_id) {
        if j.active() {
            j.cancel.cancel();
        }
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn translation_delete(
    state: State<'_, AppState>,
    jobs: State<'_, Jobs>,
    meeting_id: String,
    kind: Kind,
) -> Result<(), String> {
    let mut registry = jobs.0.lock().await;
    if registry.get(&meeting_id).is_some_and(Job::active) {
        return Err("Cancel the active translation first.".into());
    }
    storage::delete(state.db_manager.pool(), &meeting_id, kind).await?;
    registry.remove(&meeting_id);
    Ok(())
}

#[tauri::command]
pub(crate) async fn translation_start(
    state: State<'_, AppState>,
    jobs: State<'_, Jobs>,
    meeting_id: String,
    kind: Kind,
) -> Result<(), String> {
    start(
        state.db_manager.pool().clone(),
        jobs.inner().clone(),
        meeting_id,
        kind,
    )
    .await
}

async fn start(pool: SqlitePool, jobs: Jobs, id: String, kind: Kind) -> Result<(), String> {
    let cancel = CancellationToken::new();
    {
        let mut registry = jobs.0.lock().await;
        if registry.values().any(Job::active) {
            return Err(
                "A local translation is already running. Finish or cancel it first.".into(),
            );
        }
        registry.insert(
            id.clone(),
            Job {
                kind,
                status: "running",
                message: "Reading saved text…".into(),
                done: 0,
                total: 0,
                cancel: cancel.clone(),
            },
        );
    }
    tauri::async_runtime::spawn(async move {
        let result = run(&pool, &jobs, &id, kind, &cancel).await;
        if let Some(job) = jobs.0.lock().await.get_mut(&id) {
            let (status, message) = match result {
                Ok(()) => ("completed", "English is ready.".into()),
                Err(_) if cancel.is_cancelled() => (
                    "cancelled",
                    "Cancelled. Start again to resume saved batches.".into(),
                ),
                Err(message) => ("failed", message),
            };
            job.status = status;
            job.message = message;
        }
    });
    Ok(())
}

// Split long turns on sentence or word boundaries. Preserve source ownership and whitespace.
struct Piece {
    row: usize,
    text: String,
    separator: String,
}
const MAX_CHARS: usize = 1800;
const MAX_ITEMS: usize = 8;
fn split(inputs: Vec<String>) -> Vec<Piece> {
    let mut out = Vec::new();
    for (row, input) in inputs.iter().enumerate() {
        let mut rest = input.trim();
        while !rest.is_empty() {
            let limit = rest
                .char_indices()
                .nth(MAX_CHARS)
                .map_or(rest.len(), |(i, _)| i);
            let end = if limit == rest.len() {
                limit
            } else {
                let head = &rest[..limit];
                head.rfind(['.', '?', '!', '\n'])
                    .filter(|i| *i > limit / 2 && rest[*i + 1..].starts_with(char::is_whitespace))
                    .map(|i| i + 1)
                    .or_else(|| head.rfind(char::is_whitespace))
                    .unwrap_or(limit)
            };
            let (piece, tail) = rest.split_at(end);
            let next = tail.trim_start();
            out.push(Piece {
                row,
                text: piece.trim_end().to_owned(),
                separator: format!(
                    "{}{}",
                    &piece[piece.trim_end().len()..],
                    &tail[..tail.len() - next.len()]
                ),
            });
            rest = next;
        }
    }
    out
}

fn combine(
    n: usize,
    inputs: &[Piece],
    output: Vec<(String, bool)>,
) -> Result<Vec<(String, bool)>, String> {
    if inputs.len() != output.len() {
        return Err("The translation was incomplete. Retry this meeting.".into());
    }
    let mut rows = vec![(String::new(), false); n];
    for (piece, (value, review)) in inputs.iter().zip(output) {
        let row = &mut rows[piece.row];
        row.0.push_str(value.trim());
        row.0.push_str(&piece.separator);
        row.1 |= review;
    }
    Ok(rows)
}

struct Work {
    kind: Kind,
    source: Source,
    pieces: Vec<Piece>,
    count: usize,
}
impl Work {
    fn new(kind: Kind, source: Source) -> Self {
        let inputs = source.inputs();
        let count = inputs.len();
        Self {
            kind,
            source,
            pieces: split(inputs),
            count,
        }
    }
}

async fn progress(jobs: &Jobs, id: &str, done: usize, total: usize, paused: bool, message: &str) {
    if let Some(job) = jobs.0.lock().await.get_mut(id) {
        job.done = done;
        job.total = total;
        job.status = if paused { "paused" } else { "running" };
        job.message = message.to_owned();
    }
}
async fn run(
    pool: &SqlitePool,
    jobs: &Jobs,
    id: &str,
    kind: Kind,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let mut work = Vec::new();
    let mut tx = pool.begin().await.map_err(db_error)?;
    if kind != Kind::Summary {
        let src = storage::source(&mut tx, id, Kind::Transcript)
            .await?
            .ok_or("No saved transcript is available.")?;
        work.push(Work::new(Kind::Transcript, src));
    }
    if kind != Kind::Transcript {
        match storage::source(&mut tx, id, Kind::Summary).await? {
            Some(src) if !src.summary.as_ref().is_some_and(|s| s.is_english()) => {
                work.push(Work::new(Kind::Summary, src))
            }
            None if kind == Kind::Summary => return Err("Save or generate a summary first.".into()),
            _ => {}
        }
    }
    tx.commit().await.map_err(db_error)?;
    let total = work.iter().map(|w| w.pieces.len()).sum();
    if work.is_empty() {
        return Ok(());
    }
    if total == 0 {
        return Err("No saved text is available.".into());
    }
    progress(jobs, id, 0, total, false, "Checking local Qwen3.5 9B…").await;
    let engine = Engine::connect(cancel).await?;
    let mut done = 0;
    for mut item in work {
        let mut results = storage::resume(pool, id, item.kind, &item.source.hash).await?;
        if results.len() > item.pieces.len() || results.iter().any(|(s, _)| s.trim().is_empty()) {
            results.clear();
        }
        done += results.len();
        let message = format!("Translating {} locally…", item.kind.name());
        while results.len() < item.pieces.len() {
            while crate::is_recording().await {
                progress(
                    jobs,
                    id,
                    done,
                    total,
                    true,
                    "Translation will resume after recording.",
                )
                .await;
                tokio::select! {
                    _=cancel.cancelled()=>return Err("Cancelled".into()),
                    _=tokio::time::sleep(Duration::from_secs(1))=>{}
                }
            }
            if cancel.is_cancelled() {
                return Err("Cancelled".into());
            }
            progress(jobs, id, done, total, false, &message).await;
            let mut chars = 0;
            let batch: Vec<_> = item.pieces[results.len()..]
                .iter()
                .take(MAX_ITEMS)
                .take_while(|p| {
                    chars += p.text.chars().count();
                    chars <= MAX_CHARS
                })
                .map(|p| p.text.clone())
                .collect();
            if batch.is_empty() {
                return Err("A text segment exceeded the translation limit.".into());
            }
            let translated = engine.translate(&batch, cancel).await?;
            if translated.len() != batch.len() {
                return Err("The model returned an incomplete batch.".into());
            }
            results.extend(translated);
            done += batch.len();
            storage::checkpoint(pool, id, item.kind, &item.source.hash, &results).await?;
            progress(jobs, id, done, total, false, &message).await;
        }
        item.source
            .render(combine(item.count, &item.pieces, results)?)?;
        // Serialize the final cancellation check with publishing. Never replace a good copy on failure.
        let _guard = jobs.0.lock().await;
        if cancel.is_cancelled() {
            return Err("Cancelled".into());
        }
        storage::publish(pool, id, item.kind, &item.source).await?;
    }
    Ok(())
}

/// Grant the player access only to an existing audio file for this meeting.
#[tauri::command]
pub(crate) async fn translation_audio_path(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    meeting_id: String,
) -> Result<Option<String>, String> {
    let folder: Option<String> = sqlx::query_scalar(
        "SELECT folder_path FROM meetings WHERE id=? AND folder_path IS NOT NULL",
    )
    .bind(meeting_id)
    .fetch_optional(state.db_manager.pool())
    .await
    .map_err(db_error)?;
    let Some(folder) = folder.filter(|s| !s.trim().is_empty()) else {
        return Ok(None);
    };
    let path = tokio::task::spawn_blocking(move || {
        let root = std::fs::canonicalize(folder).ok()?;
        let file = crate::audio::retranscription::find_audio_file(&root).ok()?;
        if file.is_symlink() || !file.is_file() {
            return None;
        }
        let file = file.canonicalize().ok()?;
        (file.parent() == Some(root.as_path())).then_some(file)
    })
    .await
    .map_err(|_| "Could not locate meeting audio.")?;
    let Some(path) = path else { return Ok(None) };
    app.asset_protocol_scope()
        .allow_file(&path)
        .map_err(|_| "Could not enable playback for this meeting.")?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub(crate) async fn translation_export(
    app: tauri::AppHandle,
    file_name: String,
    markdown: String,
) -> Result<bool, String> {
    let name = file_name
        .trim_end_matches(".md")
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':'))
        .take(120)
        .collect::<String>();
    let path = app
        .dialog()
        .file()
        .set_file_name(format!("{name}.md"))
        .add_filter("Markdown", &["md"])
        .blocking_save_file();
    let Some(path) = path else { return Ok(false) };
    let path = path
        .into_path()
        .map_err(|_| "Choose a local Markdown file.")?;
    if path.extension().and_then(|x| x.to_str()) != Some("md") || path.is_symlink() {
        return Err("Choose a .md file for the translation.".into());
    }
    tokio::fs::write(path, markdown)
        .await
        .map_err(|_| "Could not save this Markdown file.")?;
    Ok(true)
}
