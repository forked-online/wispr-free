# Laptop benchmark — i5-1135G7, 2026-12-16

Development laptop, 4 threads, sherpa-onnx 2.0.4, release build. **Not phone numbers.** Raw data: `bench/results/` (current files are the split runs; the one-pass files are in git history at `f634d90`). Method: `bench/README.md`.

## All 20 clips, one pass per clip

| Model | 30 s class p50 / p95 | WER | WER, noisy clips | Peak RSS (2 min clip) |
|---|---|---|---|---|
| Parakeet 0.6B v2 int8 | 2.4 s / 3.0 s | 2.5% | 7.1% | 4056 MB |
| Parakeet 110M int8 | 0.8 s / 1.0 s | 3.4% | 11.9% | 1762 MB |
| Moonshine v2 tiny-en | 1.0 s / 1.2 s | 168% | 26.2% | 4135 MB |

Moonshine is fine up to 33 s. On the 87–116 s clips it repeats one sentence until it hits its output limit, which is where the 168% comes from.

## One clip cut to different lengths (`long-02.wav`, one run each)

Peak RSS in MB / time in ms:

| Length | Parakeet 0.6B | Parakeet 110M | Moonshine |
|---|---|---|---|
| 5 s | 1123 / 319 | 281 / 112 | 151 / 92 |
| 10 s | 1229 / 483 | 339 / 274 | 151 / 182 |
| 15 s | 1337 / 725 | 421 / 406 | 199 / 340 |
| 20 s | 1363 / 992 | 441 / 500 | 222 / 573 |
| 30 s | 1601 / 1910 | 613 / 779 | 344 / 946 |
| 40 s | 1789 / 3183 | 661 / 1148 | 600 / 1642 |
| 60 s | 2295 / 5032 | 998 / 1790 | 1204 / 11167 (repeats itself) |

## What follows

1. One-pass decoding of long clips is out for every model. Split into pieces of at most 20 s.
2. Parakeet 0.6B is above the 1.2 GB pass bar from about 10 s of audio even when split. Unless the phone measures lower, it fails the user's bar, and Parakeet 110M is the best model that passes. The user decides whether to raise the bar for phones with a lot of RAM.
3. 110M is close in accuracy here (3.4% vs 2.5%) at about a third of the time and memory. This set is read American English; own-voice clips could change that.

## After splitting into pieces of at most 20 s (T32)

| Model | 30 s class p50 / p95 | 2 min clip | WER | Peak RSS | Pass bar |
|---|---|---|---|---|---|
| Parakeet 0.6B v2 int8 | 2.4 s / 3.4 s | 9.0 s | 2.5% | 1497 MB | fails time and memory |
| Parakeet 110M int8 | 0.8 s / 1.1 s | 3.3 s | 3.5% | 504 MB | passes |
| Moonshine v2 tiny-en | 0.7 s / 1.0 s | 3.8 s | 5.6% | 249 MB | passes |

Moonshine no longer repeats itself. No cut landed inside a word in the clips checked, but a sentence that ends at a cut sometimes loses its full stop ("wish to be one And with this").
