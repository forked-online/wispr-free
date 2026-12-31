use serde::Serialize;

pub const SHERPA_VERSION: &str = "2.0.4";
pub const MEDIUM_P95_LIMIT_MS: f64 = 3000.0;
pub const PEAK_RSS_LIMIT_MB: f64 = 1228.8;
pub const WER_LIMIT: f64 = 0.08;

#[derive(Clone, Debug, Serialize)]
pub struct ClipResult {
    pub file: String,
    pub class: String,
    pub duration_s: f64,
    pub latency_ms: f64,
    pub latencies_ms: Vec<f64>,
    pub rtf: f64,
    pub words: usize,
    pub errors: usize,
    pub wer: Option<f64>,
    pub hypothesis: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PassResult {
    pub latency: bool,
    pub rss: bool,
    pub wer: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    pub device: String,
    pub cpu: Option<String>,
    pub model: String,
    pub threads: u8,
    pub repeat: u8,
    pub unix_time: u64,
    pub build_profile: &'static str,
    /// `None` for a model that runs in another engine.
    pub sherpa_version: Option<&'static str>,
    pub load_ms: f64,
    pub peak_rss_mb: Option<f64>,
    pub medium_p50_ms: Option<f64>,
    pub medium_p95_ms: Option<f64>,
    pub wer_total: Option<f64>,
    pub wer_noisy: Option<f64>,
    pub silence_hypotheses: usize,
    pub pass: PassResult,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub warmup: bool,
    pub summary: Summary,
    pub clips: Vec<ClipResult>,
}

/// Nearest-rank percentile: sorted value at ceil(p*n/100), with rank clamped to one.
pub fn nearest_rank(values: &[f64], percentile: usize) -> Option<f64> {
    if values.is_empty() || percentile == 0 || percentile > 100 {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = percentile.saturating_mul(sorted.len()).div_ceil(100).max(1);
    sorted.get(rank - 1).copied()
}

pub fn peak_rss_mb(status: &str) -> Option<f64> {
    status.lines().find_map(|line| {
        let value = line.strip_prefix("VmHWM:")?.split_whitespace().next()?;
        let kb = value.parse::<u64>().ok()?;
        Some(kb as f64 / 1024.0)
    })
}

pub fn total_wer(counts: &[(usize, usize)]) -> Option<f64> {
    let (errors, words) = counts
        .iter()
        .fold((0usize, 0usize), |(e, w), (next_e, next_w)| {
            (e.saturating_add(*next_e), w.saturating_add(*next_w))
        });
    (words > 0).then_some(errors as f64 / words as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_percentiles_cover_single_even_and_twenty_values() {
        assert_eq!(nearest_rank(&[8.0], 50), Some(8.0));
        assert_eq!(nearest_rank(&[1.0, 2.0, 3.0, 4.0], 50), Some(2.0));
        assert_eq!(
            nearest_rank(&(1..=20).map(f64::from).collect::<Vec<_>>(), 95),
            Some(19.0)
        );
    }

    #[test]
    fn parses_peak_rss_from_proc_status_in_megabytes() {
        assert_eq!(peak_rss_mb("Name:\ttest\nVmHWM:\t2048 kB\n"), Some(2.0));
        assert_eq!(peak_rss_mb("Name:\ttest\n"), None);
    }

    #[test]
    fn summary_accumulates_word_errors_before_dividing() {
        assert_eq!(total_wer(&[(1, 4), (0, 2)]), Some(1.0 / 6.0));
        assert_eq!(total_wer(&[(0, 0)]), None);
    }
}
