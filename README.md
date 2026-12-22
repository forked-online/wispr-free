# Wispr Free

**Speak instead of typing. Keep your Android keyboard.**

Wispr Free is a free dictation app for Android. Tap a text box, tap the floating button, speak, then tap ✓. Your words go into the box. A speech model on your phone does the work, so your voice is never uploaded. After one model download, it is designed to work offline. Opening the model catalog in the app contacts GitHub to check for a newer list of models; nothing else is sent, but GitHub sees your IP address. Optional Generate and Polish actions (off by default, with your own key) send text to the provider you choose, while speech to text stays on your phone.

## Status

**Version 0.1.0 is out.** [Download it from the latest release](https://github.com/forked-online/wispr-free/releases/latest) and follow the [install guide](docs/install.md). It was tested by hand on one phone, an iQOO Neo 10.

- **Built:** the setup, home, speech model and license screens, the floating button, recording, transcription, and inserting the text.
- **Tested:** with automated tests, on a laptop, and by hand on one phone.
- **Not done yet:** the full phone checklist, and measuring speed and memory use on a phone. See the [known gaps](docs/agent-context/KNOWN-GAPS.md).

Releases are APK files on GitHub. Every release is signed by the certificate with SHA-256 fingerprint `E5:7A:09:3E:5E:FF:B1:95:70:02:A9:F5:54:EC:6C:F2:BC:A0:AD:62:A0:0D:87:92:62:6A:C7:05:66:6B:C8:C1`. F-Droid and Google Play may follow.

## Speech models

The app suggests an English model for your phone. The catalog also includes experimental Hindi, Tamil, and multilingual models marked **Testing**. Hold the floating button and choose **Model** to switch between downloaded models.

| Name in the app | Model | Download |
|---|---|---|
| Most accurate | Parakeet TDT 0.6B v2 | 661 MB |
| Balanced | Parakeet TDT 110M | 136 MB |
| Light | Moonshine Tiny v2 | 44 MB |

[`PRODUCT.md`](PRODUCT.md) describes what the app should do, and what must be proven before a release.

## Preview

Open [`index.html`](index.html) in a browser. The phone on that page is a simulation and never uses your microphone. Older design ideas are in [`prototypes/`](prototypes/).

## Build and test

[`android/README.md`](android/README.md) lists what you need and how to build the APK. The quick tests run on Linux, with the packages that the Rust job in [`ci.yml`](.github/workflows/ci.yml) installs:

```sh
cargo test --workspace
(cd app && pnpm install --frozen-lockfile && pnpm test)
```

Changes go to the `develop` branch; `main` is the stable version. Maintainers: see [how to make a release](docs/release.md).

## Contributing

Follow the [contribution guide](CONTRIBUTING.md) for issues, specs, and pull requests. The [Code of Conduct](CODE_OF_CONDUCT.md) covers participation and private reporting.

## License

GPL-3.0 — see [`LICENSE`](LICENSE) and [`NOTICE.md`](NOTICE.md).
