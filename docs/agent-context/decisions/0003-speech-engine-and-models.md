# 0003 — Speech engine and models

- **Status:** accepted 2026-11-23. RAM thresholds are provisional laptop-derived values pending the phone benchmark (T37).
- **Evidence:** `research/speech-stack.md`; T30 pins sherpa-onnx 2.0.4 per the implementation ticket.

## Decision
- **Engine:** official `sherpa-onnx` Rust crate (2.0.4, Apache-2.0, k2-fsa). Offline (non-streaming) recognizer; the whole clip is transcribed after ✓.
- **English model tiers** (same NeMo transducer code path for both Parakeet models):

| Tier | Model | Download | License | Notes |
|---|---|---|---|---|
| high | Parakeet TDT 0.6B v2 int8 | ~482 MB (~661 MB on disk) | CC-BY-4.0 | Punctuation and casing built in |
| standard | Parakeet 110M int8 | ~108 MB | CC-BY-4.0 (verify on its card) | Same code path |
| lite | Moonshine v2 tiny-en | ~30 MB | MIT | Ultra-light; check punctuation output in BENCH |

- **Default selection (user decision):** at onboarding the app recommends a tier from total RAM and benchmark results; the user can override. Laptop runs show 0.6B fails the 1.2 GB peak-memory bar (1,497 MB), while 110M and Moonshine pass (504 MB and 249 MB). Provisional manifest thresholds are 3.5 GB for 110M and 0 for Moonshine; 0.6B is never automatically recommended. Revisit these values with the phone benchmark (T37); see [`research/bench-laptop-i5-1135g7.md`](../research/bench-laptop-i5-1135g7.md).
- **Pass bar on the iQOO Neo 10R (user decision):** for a 30 s clip, ✓ to text in ≤ 3 s, peak RAM ≤ 1.2 GB, WER ≤ 8% on the fixed 20-clip English set. A tier is offered as "recommended" on a device class only if it passes.
- **Whisper:** not a default, because sherpa-onnx truncates input at about 30 s.
- **Long clips:** cap recording at 2 min. Never decode them in one pass: split at the quietest moment so that no piece is longer than 20 s (decided 2026-12-16 from `research/bench-laptop-i5-1135g7.md`). No Silero VAD for the MVP; add it only if cuts land inside words on real recordings.
- **Integrity:** every manifest entry pins a Hugging Face **commit hash** URL plus SHA-256 and byte size. Never pin by GitHub release tag name: the Parakeet int8 tarballs were re-uploaded under the same names on 2026-11-07.
- **Supply chain:** the upstream build script does not checksum downloaded native libraries. `scripts/fetch-sherpa.sh` verifies pinned SHA-256 hashes and `.cargo/config.toml` directs the build script to that local archive cache; CI fetches the Linux archive before sherpa checks.
- **Acceleration:** CPU-only for the MVP. NNAPI is measured in BENCH as information only; there are no QNN builds for SM8635.

## Indian languages (final ticket)
First candidate: Meta Omnilingual 300M int8 (Apache-2.0; sherpa-onnx packages it). Parakeet v3 covers neither Hindi nor Tamil. IndicConformer's ONNX layout can't be loaded by sherpa-onnx. Never use non-English Moonshine (non-commercial license).
