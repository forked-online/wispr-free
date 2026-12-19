//! "Compare on your phone" (#93): Kotlin records and runs each model in its own process;
//! this side checks the ids, saves the numbers and hands the rows to the UI.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, State};
use wispr_core::compare::{self as core_compare, Measurement};
use wispr_core::Result as CoreResult;

use crate::error::ApiResult;
use crate::models::{blocking, ModelsState};
use crate::system::platform;

/// What `SystemPlugin.compareRun` answers. The text goes to the UI and is never saved.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareRun {
    audio_ms: u64,
    rows: Vec<CompareRow>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CompareRow {
    Measured {
        id: String,
        text: String,
        load_ms: u64,
        transcribe_ms: u64,
        peak_bytes: Option<u64>,
    },
    /// The helper process crashed, timed out or reported an error.
    Failed { id: String },
    /// Cancelled before this model started.
    Skipped { id: String },
}

fn save_numbers(root: &Path, run: &CompareRun, now: u64) -> CoreResult<()> {
    let mut measured = Vec::new();
    let mut failed = Vec::new();
    for row in &run.rows {
        match row {
            CompareRow::Measured {
                id,
                load_ms,
                transcribe_ms,
                peak_bytes,
                ..
            } => measured.push(Measurement {
                id: id.clone(),
                load_ms: *load_ms,
                transcribe_ms: *transcribe_ms,
                peak_bytes: *peak_bytes,
                audio_ms: run.audio_ms,
                date: now,
            }),
            CompareRow::Failed { id } => failed.push(id.as_str()),
            CompareRow::Skipped { .. } => {}
        }
    }
    core_compare::record(root, &measured, &failed)
}

/// Starts recording one sentence (at most 15 s, kept in memory).
#[tauri::command]
pub async fn compare_record(app: AppHandle) -> ApiResult<()> {
    platform::compare_record(&app).await
}

/// Stops the recording and runs it through each model, one helper process per model.
#[tauri::command]
pub async fn compare_run(
    app: AppHandle,
    state: State<'_, ModelsState>,
    ids: Vec<String>,
) -> ApiResult<CompareRun> {
    let ids = state.installed_ids(&ids)?;
    let run = platform::compare_run(&app, &ids).await?;
    let root = state.root().to_path_buf();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let saved = run.clone();
    blocking(move || save_numbers(&root, &saved, now)).await?;
    Ok(run)
}

/// Drops the recording, or stops the run before the next model.
#[tauri::command]
pub async fn compare_cancel(app: AppHandle) -> ApiResult<()> {
    platform::compare_cancel(&app).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kotlin_answer() -> serde_json::Value {
        json!({"audioMs": 3200, "rows": [
            {"outcome": "measured", "id": "a", "text": "hello there", "loadMs": 900, "transcribeMs": 410, "peakBytes": 312_000_000},
            {"outcome": "measured", "id": "b", "text": "", "loadMs": 1200, "transcribeMs": 2000, "peakBytes": null},
            {"outcome": "failed", "id": "c"},
            {"outcome": "skipped", "id": "d"},
        ]})
    }

    #[test]
    fn rows_round_trip_the_answer_kotlin_sends() {
        let run: CompareRun = serde_json::from_value(kotlin_answer()).expect("kotlin answer");
        assert_eq!(run.rows.len(), 4);
        assert_eq!(
            serde_json::to_value(run).expect("serialize"),
            kotlin_answer()
        );
    }

    #[test]
    fn only_numbers_are_saved_and_a_failed_model_loses_its_old_numbers() {
        let root = tempfile::tempdir().expect("temp dir");
        let old = |id: &str| Measurement {
            id: id.into(),
            load_ms: 1,
            transcribe_ms: 1,
            peak_bytes: None,
            audio_ms: 1,
            date: 1,
        };
        core_compare::record(root.path(), &[old("c"), old("d")], &[]).expect("old run");
        let run: CompareRun = serde_json::from_value(kotlin_answer()).expect("kotlin answer");
        save_numbers(root.path(), &run, 1_766_000_000).expect("save");
        let saved = core_compare::load(root.path());
        let ids: Vec<&str> = saved.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            ["d", "a", "b"],
            "skipped keeps its old numbers, failed loses them"
        );
        assert_eq!(
            saved[1],
            Measurement {
                id: "a".into(),
                load_ms: 900,
                transcribe_ms: 410,
                peak_bytes: Some(312_000_000),
                audio_ms: 3200,
                date: 1_766_000_000,
            }
        );
        let file = std::fs::read_to_string(root.path().join(core_compare::RESULTS_FILE))
            .expect("results file");
        assert!(!file.contains("hello"), "the text is never saved");
    }
}
