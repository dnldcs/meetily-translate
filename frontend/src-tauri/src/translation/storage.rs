//! Read the source and publish under one SQLite snapshot. No writes to meeting content.
use super::{summary::Summary, Document, Kind, Row};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{SqliteConnection, SqlitePool};

const PROMPT_VERSION: i64 = 1;
const MODEL: &str = "qwen3.5:9b";

pub(super) fn db_error(_: sqlx::Error) -> String {
    "Unable to access the local translation library. Open the meeting and retry.".into()
}

pub(super) struct Source {
    pub hash: String,
    pub rows: Vec<Row>,
    pub summary: Option<Summary>,
}

fn digest(data: &impl Serialize) -> Result<String, String> {
    let bytes = serde_json::to_vec(data).map_err(|_| "Could not read saved text.")?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

impl Source {
    pub fn inputs(&self) -> Vec<String> {
        match &self.summary {
            Some(s) => s.texts(),
            None => self.rows.iter().map(|r| r.es.clone()).collect(),
        }
    }

    pub fn render(&mut self, values: Vec<(String, bool)>) -> Result<(), String> {
        if let Some(summary) = &self.summary {
            self.rows[0].review = values.iter().any(|(_, review)| *review);
            self.rows[0].en =
                summary.render(&values.into_iter().map(|(s, _)| s).collect::<Vec<_>>())?;
        } else {
            if self.rows.len() != values.len() {
                return Err("Incomplete transcript translation.".into());
            }
            for (row, (text, review)) in self.rows.iter_mut().zip(values) {
                row.en = text;
                row.review = review;
            }
        }
        Ok(())
    }
}

type Segment = (
    String,
    String,
    Option<f64>,
    Option<String>,
    Option<f64>,
    String,
);

pub(super) async fn source(
    conn: &mut SqliteConnection,
    meeting: &str,
    kind: Kind,
) -> Result<Option<Source>, String> {
    match kind {
        Kind::Transcript => {
            let segments: Vec<Segment> = sqlx::query_as(
                "SELECT id,transcript,audio_start_time,speaker,audio_end_time,timestamp
                 FROM transcripts WHERE meeting_id=? ORDER BY audio_start_time ASC, rowid ASC",
            )
            .bind(meeting)
            .fetch_all(conn)
            .await
            .map_err(db_error)?;
            if segments.is_empty() {
                return Ok(None);
            }
            let hash = digest(&segments)?;
            let rows = segments
                .into_iter()
                .map(|(id, es, seconds, speaker, _, _)| Row {
                    id,
                    es,
                    seconds,
                    speaker,
                    ..Default::default()
                })
                .collect();
            Ok(Some(Source {
                hash,
                rows,
                summary: None,
            }))
        }
        Kind::Summary => {
            let saved: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT LOWER(status), result FROM summary_processes WHERE meeting_id=?",
            )
            .bind(meeting)
            .fetch_optional(conn)
            .await
            .map_err(db_error)?;
            let Some((status, raw)) = saved else {
                return Ok(None);
            };
            if matches!(status.as_str(), "pending" | "processing") {
                return Err("Wait for summary generation to finish.".into());
            }
            let Some(raw) = raw.filter(|v| !matches!(v.trim(), "" | "null" | "{}")) else {
                return Ok(None);
            };
            let summary = Summary::parse(&raw)?;
            let es = summary.render(&summary.texts())?;
            let hash = digest(&es)?;
            let rows = vec![Row {
                id: "summary".into(),
                es,
                ..Default::default()
            }];
            Ok(Some(Source {
                hash,
                rows,
                summary: Some(summary),
            }))
        }
        Kind::Both => Err("Select a single document to read.".into()),
    }
}

pub(super) async fn published(
    conn: &mut SqliteConnection,
    meeting: &str,
    kind: Kind,
    current: Option<&Source>,
) -> Result<Option<Document>, String> {
    let stored: Option<(String, String)> = sqlx::query_as(
        "SELECT source_hash,rows_json FROM translation_documents WHERE meeting_id=? AND kind=?",
    )
    .bind(meeting)
    .bind(kind.name())
    .fetch_optional(conn)
    .await
    .map_err(db_error)?;
    let Some((hash, data)) = stored else {
        return Ok(None);
    };
    let rows: Vec<Row> =
        serde_json::from_str(&data).map_err(|_| "Unable to load the saved English copy.")?;
    let stale = current.is_none_or(|src| src.hash != hash);
    Ok(Some(Document::new(rows, stale)))
}

pub(super) async fn resume(
    pool: &SqlitePool,
    meeting: &str,
    kind: Kind,
    hash: &str,
) -> Result<Vec<(String, bool)>, String> {
    let stored:Option<String>=sqlx::query_scalar(
        "SELECT pieces_json FROM translation_checkpoints WHERE meeting_id=? AND kind=? AND source_hash=?
        AND model=? AND prompt_version=?"
    ).bind(meeting).bind(kind.name()).bind(hash).bind(MODEL).bind(PROMPT_VERSION)
      .fetch_optional(pool).await.map_err(db_error)?;
    Ok(stored
        .and_then(|data| serde_json::from_str(&data).ok())
        .unwrap_or_default())
}

pub(super) async fn checkpoint(
    pool: &SqlitePool,
    meeting: &str,
    kind: Kind,
    hash: &str,
    pieces: &[(String, bool)],
) -> Result<(), String> {
    let data = serde_json::to_string(pieces).map_err(|_| "Could not save progress.")?;
    sqlx::query(
        "INSERT OR REPLACE INTO translation_checkpoints
                (meeting_id,kind,source_hash,model,prompt_version,pieces_json)
                VALUES (?,?,?,?,?,?)",
    )
    .bind(meeting)
    .bind(kind.name())
    .bind(hash)
    .bind(MODEL)
    .bind(PROMPT_VERSION)
    .bind(data)
    .execute(pool)
    .await
    .map_err(db_error)?;
    Ok(())
}

pub(super) async fn publish(
    pool: &SqlitePool,
    meeting: &str,
    kind: Kind,
    result: &Source,
) -> Result<(), String> {
    let rows =
        serde_json::to_string(&result.rows).map_err(|_| "Could not save translated text.")?;
    let mut tx = pool.begin().await.map_err(db_error)?;
    // Reserve the writer before re-reading the source. A rollback also restores the checkpoint.
    sqlx::query("DELETE FROM translation_checkpoints WHERE meeting_id=? AND kind=?")
        .bind(meeting)
        .bind(kind.name())
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let current = source(&mut tx, meeting, kind).await?;
    if current.as_ref().is_none_or(|s| s.hash != result.hash) {
        return Err("The source changed during translation. Save your edits and refresh.".into());
    }
    sqlx::query(
        "INSERT OR REPLACE INTO translation_documents
        (meeting_id,kind,source_hash,model,prompt_version,rows_json) VALUES (?,?,?,?,?,?)",
    )
    .bind(meeting)
    .bind(kind.name())
    .bind(&result.hash)
    .bind(MODEL)
    .bind(PROMPT_VERSION)
    .bind(rows)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)
}

pub(super) async fn delete(pool: &SqlitePool, meeting: &str, kind: Kind) -> Result<(), String> {
    let mut tx = pool.begin().await.map_err(db_error)?;
    for statement in [
        "DELETE FROM translation_checkpoints WHERE meeting_id=? AND (kind=? OR ?='both')",
        "DELETE FROM translation_documents WHERE meeting_id=? AND (kind=? OR ?='both')",
    ] {
        sqlx::query(statement)
            .bind(meeting)
            .bind(kind.name())
            .bind(kind.name())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
    }
    tx.commit().await.map_err(db_error)
}
