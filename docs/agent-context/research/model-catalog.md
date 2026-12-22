# Model catalog: first facts (2026-12-18)

> **Correction (2026-12-22):** the test phone is an **iQOO Neo 10** (Snapdragon 8s Gen 4, 12 GB RAM, OriginOS 6), seen in its About phone screen. This file researched the **Neo 10R** (Snapdragon 8s Gen 3 / SM8635); its device-specific facts do not apply. The chip matters for NPU work (#95).

For the maintainer's idea of a large catalog that users test on their own phone. Decided on 2026-12-18: a list we check, updated online (#94); NPU later (#95).

- **The NPU is not used.** `crates/wispr-core/src/sherpa.rs` sets `provider = "cpu"`, with up to 4 threads (`crates/wispr-android/src/lib.rs`).
- **Recommendation:** Parakeet 0.6B has `recommend_min_ram_bytes: null`, so it is never recommended. The maintainer found it good and fast on an iQOO Neo 10 (Snapdragon 8s Gen 4). Not measured.
- **Delete:** every downloaded model has a Delete button, also the active one (#92). Deleting the active clears `active-model.json`; the dictation service closes the loaded engine and asks for a model on the next use.
- **sherpa-onnx 2.0.4** (our pinned version) has config structs for NeMo transducer, Whisper, Canary, SenseVoice, Moonshine, Omnilingual CTC, Qwen3-ASR, Cohere Transcribe, FunASR-Nano and others. We map only NeMo transducer and Moonshine v2. None of the others has been run by us.

| Candidate | Languages (model card) | License | Size |
|---|---|---|---|
| Parakeet 0.6B v3 | 25 European | CC-BY-4.0 | 670 MB of ONNX files |
| Qwen3-ASR 0.6B | 30, including Hindi, not Tamil | Apache-2.0 | 981 MB of ONNX files |
| Omnilingual CTC 300M | 1600+, including Hindi and Tamil | Apache-2.0 | 292 MB archive |
| Cohere Transcribe 2.0 nano | 14, no Hindi or Tamil | Apache-2.0 | 515 MB archive |
| Whisper turbo | 99, including Hindi and Tamil | MIT | 1035 MB of int8 files |

**Indian languages:** AI4Bharat publishes one IndicConformer model per language under MIT (Hindi, Tamil, Telugu, Kannada, Malayalam, Bengali, Marathi, Gujarati, Punjabi, Odia, Assamese, Urdu and more). Third parties have sherpa-onnx conversions on Hugging Face, for example for Tamil, Telugu and Malayalam. Omnilingual's language list has the same twelve.

**NPU:** sherpa-onnx publishes Qualcomm (QNN) builds of some models, such as Moonshine and Nemotron streaming. Its prebuilt chip list has SM8650 and others but not SM8635 (Snapdragon 8s Gen 3); the list of generic QNN builds was not tested on that chip. No offline Parakeet TDT was found there. QNN also needs Qualcomm's own libraries: check their license against GPL-3.0 and F-Droid first.

Sources: Hugging Face model cards and file lists; sherpa-onnx releases `asr-models`, `asr-models-qnn-3`, `asr-models-qnn-binary-3`.
