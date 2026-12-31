# wispr-bench

Run the desktop benchmark from the repository root after downloading the models into the standard model store:

```sh
cargo run --release -p wispr-core --example wispr-bench --features bench,sherpa,tinyasr -- \
  --model parakeet-tdt-0-6b-v2-int8 --threads 4 --device 'laptop <CPU name>' \
  --out bench/results/laptop-<CPU>-<model>-<date>.json
```

The model ids are `parakeet-tdt-0-6b-v2-int8`, `parakeet-tdt-110m-int8`, `moonshine-tiny-en-v2`, and any other speech-to-text id in `crates/wispr-core/assets/models.json`, such as `tinyasr-en-es-it-pt`. Options also accept `--clips <dir>`, `--models-root <dir>` (default `$HOME/.cache/wispr-free`), and `--repeat 1..20` (default 3). Without `--out`, the JSON report is written to stdout; the readable per-clip table and summary go to stderr. Invalid arguments exit 2 and runtime errors exit 1.

Each clip reports its manifest duration, median measured ✓→text latency, all repeat latencies, real-time factor (latency divided by duration), reference word count, edit count, word error rate, and hypothesis. The first clip gets one unmeasured warm-up call. Model load time is reported separately. Summary p50/p95 use nearest-rank percentiles over every measured latency for the `medium` class; WER aggregates edit and reference-word counts before division. No-reference silence clips have a null per-clip WER. Peak RSS is Linux `VmHWM` after the run. Pass flags compare medium p95 with 3,000 ms, peak RSS with 1,228.8 MB, and aggregate WER with 0.08.

Laptop measurements describe only that laptop's CPU and runtime. They say nothing about phone speed; repeat the protocol on the target phone before choosing an Android model tier.
