# Benchmark clips

The 19 speech clips are from [LibriSpeech dev-clean-2](https://www.openslr.org/31/), licensed CC BY 4.0. Attribution: Vassil Panayotov, Guoguo Chen, Daniel Povey, and Sanjeev Khudanpur, “LibriSpeech: an ASR corpus based on public domain audio books,” ICASSP 2015.

The supplied utterances were joined into the durations listed in `manifest.json`, converted from FLAC to 16 kHz mono 16-bit PCM WAV, and pink noise was added to three short clips. The silence clip was generated and is CC0-1.0. No speech was recorded by the app author for this set.

To add author-recorded English clips, use the duration classes in the manifest, export each as 16 kHz mono 16-bit PCM WAV, write an exact transcript and recording condition, and identify the applicable license and source. Keep filenames within the core safe filename rule. Update the manifest and its class-count validation together; obtain consent from anyone whose voice is recorded.
