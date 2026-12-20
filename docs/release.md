# Making a release

For the maintainer. Pushing a version tag makes a **draft** release. Nobody sees it until you publish it.

## Once: the signing key

Android only installs an update that is signed with the same key. If you lose the key, people can't update. If someone else gets it, they can sign fake updates.

1. Create the key, outside this repository:

   ```sh
   keytool -genkeypair -v -keystore wispr-free-release.jks -alias wispr-free -keyalg RSA -keysize 4096 -validity 10000
   ```

   If it asks for a separate key password, press Enter to use the same one. The workflow expects one password for both.
2. Keep two offline backups of the file and its password, in two places. Never commit them.
3. Show the fingerprint, the line that starts with `SHA256:`. It is public.

   ```sh
   keytool -list -v -keystore wispr-free-release.jks -alias wispr-free
   ```

4. Add these to the repository, under **Settings > Secrets and variables > Actions**:

   | Name | Kind | Value |
   |---|---|---|
   | `ANDROID_KEYSTORE_BASE64` | Secret | Output of `base64 -w0 wispr-free-release.jks` |
   | `ANDROID_KEYSTORE_PASSWORD` | Secret | The password |
   | `ANDROID_KEY_ALIAS` | Secret | `wispr-free` |
   | `ANDROID_CERT_SHA256` | **Variable** | The fingerprint, with or without colons |

5. Write the fingerprint in `README.md`, `docs/install.md` and [decision 0005](agent-context/decisions/0005-distribution-and-licensing.md).

## Every release

1. **Set the version**, the same in all three files. Then run `cargo check`, which updates `Cargo.lock`.
   - `app/src-tauri/tauri.conf.json`
   - `Cargo.toml`, under `[workspace.package]`
   - `app/package.json`
2. **Test on a phone.** Download `wispr-free-android-unsigned` from the CI run of that commit, then sign it. `read -rs` asks for the password without showing it.

   ```sh
   read -rs ANDROID_KEYSTORE_PASSWORD; export ANDROID_KEYSTORE_PASSWORD
   ANDROID_KEY_ALIAS=wispr-free scripts/release.sh sign <keystore> app-universal-release-unsigned.apk test.apk
   ```

   Follow [`device-test.md`](agent-context/device-test.md). A test build signed with the debug key must be uninstalled first.
3. **Write down the phone** in [`tested-devices.txt`](tested-devices.txt). Without a line for this version, the release fails.
4. **Merge to `main`** and wait until CI is green.
5. **Tag that commit** and push the tag:

   ```sh
   git tag v0.1.0 <commit> && git push origin v0.1.0
   ```

6. **Check the draft.** Read the notes. Download both files and check them like a user would, with the [install guide](install.md#2-check-the-file). Install the APK on the phone from its browser.
7. **Publish** the draft on GitHub.
8. **First release only:** remove "no release yet" from `README.md`, `docs/install.md` and `index.html`, and add the download link there.

If the workflow fails, nothing is published. If the problem was only a setting, run it again. If the code has to change, use a new version number. Delete an old draft before you run the workflow again for the same tag.

## Test builds

Every push to `develop` that passes CI replaces the **`test`** pre-release with `wispr-free-test-arm64.apk` and its `SHA256SUMS`. It is signed with the release key, so it installs over a stable release and over the previous test build. It shares the version number of the next release, which Android accepts as an update. Nobody has checked a test build on a phone. GitHub never marks it as the latest release.

Download: `https://github.com/forked-online/wispr-free/releases/download/test/wispr-free-test-arm64.apk`.

Until the signing secrets above exist, the `Test build` job skips and CI stays green. A phone that has a build signed with the debug key must uninstall it once, which deletes the app's models and settings.

## Version numbers

Use three plain numbers, like `1.2.3`. Android compares a whole number, the `versionCode`, and refuses to go back to a lower one. Tauri works it out:

```
versionCode = major × 1000000 + minor × 1000 + patch
```

So `0.1.0` is 1000, `0.1.1` is 1001 and `1.0.0` is 1000000. It goes up with every higher version, as long as minor and patch stay below 1000. Names like `1.2.3-beta` would get the same number as `1.2.3`. The workflow refuses both. Never release a lower version than the last one, and don't set `versionCode` or `autoIncrementVersionCode` in `tauri.conf.json`.
