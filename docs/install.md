# Install Wispr Free

> **There is no release yet.** You can't download the app today. So far only the maintainer has tried it on a phone. This guide is ready for the first release.

You need a phone with Android 13 or newer and a 64-bit ARM processor. The catalog includes English models and experimental Hindi, Tamil, and multilingual models marked **Testing**.

## 1. Download

Open the [releases page](https://github.com/forked-online/wispr-free/releases) on your phone. Under the newest version, tap the file that ends in `-arm64.apk`.

Only download Wispr Free from that page.

## 2. Check the file

You can skip this step. It shows that you have the real file, and it needs a computer.

**The checksum** is a long code worked out from the file. If one byte of the file changes, the code changes too. Work it out yourself:

- Linux: `sha256sum wispr-free-*-arm64.apk`
- Mac: `shasum -a 256 wispr-free-*-arm64.apk`
- Windows (PowerShell): `Get-FileHash wispr-free-*-arm64.apk`

Compare it with the code in the release notes. Capital letters don't matter. If the codes differ, delete the file and download it again.

**The fingerprint** shows who signed the app. It stays the same for every version. To see it you need `apksigner`, from the Android SDK build tools:

```sh
apksigner verify --print-certs wispr-free-*-arm64.apk
```

Compare the "certificate SHA-256 digest" with the fingerprint in the release notes. It must be:

```
E5:7A:09:3E:5E:FF:B1:95:70:02:A9:F5:54:EC:6C:F2:BC:A0:AD:62:A0:0D:87:92:62:6A:C7:05:66:6B:C8:C1
```

`apksigner` prints it in lower case without colons. Both forms are the same fingerprint.

Your phone checks the signer too: it refuses an update that someone else signed.

## 3. Install

1. Tap the downloaded file.
2. Your phone may say that your browser isn't allowed to install apps. Open the settings it offers, allow it, then go back.
3. Tap **Install**.

You can take that permission away from your browser afterwards.

## 4. Set it up

Open Wispr Free. It takes you through these steps:

1. **What it reads, and why.** Read this before you agree.
2. **Turn on the service.** In the Accessibility settings, find **Wispr Free dictation** and turn it on. It may be under "Downloaded apps" or "Installed services".
3. **Let it hear you.** When your phone asks, choose **While using the app**.
4. **Pick a speech model.** This is the only download. The files come from huggingface.co. After that, dictation works offline.

| Name in the app | Model | Download |
|---|---|---|
| Most accurate | Parakeet TDT 0.6B v2 | 661 MB |
| Balanced | Parakeet TDT 110M | 136 MB |
| Light | Moonshine Tiny v2 | 44 MB |

The app marks one as "Best for your phone". To switch between downloaded models while using another app, hold the floating button and choose **Model**. Your selection takes effect on the next dictation.

### The switch is greyed out?

Android locks this switch for apps that didn't come from an app store. You can unlock it:

1. In Wispr Free, tap **The switch is greyed out?**, then **Open app info**.
2. Tap **⋮** at the top right. If it isn't there, tap the greyed-out switch once and come back.
3. Tap **Allow restricted settings**.
4. Go back and turn on the service.

### vivo and iQOO phones

These phones like to stop apps to save power. Then the round button disappears. Two settings help. **The names may be different on your phone.**

- **Battery.** Open the battery settings, find Wispr Free and choose "Don't optimize" or "Unrestricted".
- **Autostart.** In your phone's Settings, search for "Autostart" and turn it on for Wispr Free.

Some phones also have **Settings > Battery > Background power consumption management**. If you see it, allow Wispr Free there. We have not checked these steps on a phone yet.

## 5. Use it

1. Tap a text box in another app. A round button appears at the right edge. You can drag it up or down.
2. Tap the button and speak, for up to two minutes.
3. Tap the check mark. Your words appear in the box. Tap the cross instead to throw the recording away.

Wispr Free never presses Send.

## Updates

Wispr Free doesn't look for updates itself. You can:

- **Do it by hand.** Download the new file and install it over the old app. Your models and settings stay.
- **Use [Obtainium](https://github.com/ImranR98/Obtainium)**, a free app that watches release pages. Tap **Add app**, enter `https://github.com/forked-online/wispr-free` and tap **Add**. This only works once there is a release.

After an update, open Wispr Free once and check that it says "Ready to talk".

## Uninstall

Uninstall it like any other app. That deletes the speech models, your settings and everything else Wispr Free stored. There are no saved recordings to delete.

These stay: text you already put into other apps, the last text it copied, and the `.apk` file in your downloads.

To free up space but keep the app, open **See all models** and delete the models you don't use.

## If something goes wrong

**The round button doesn't appear.**
- Open Wispr Free. It marks what needs fixing.
- Tap inside the text box, so that you could type there.
- It never appears for password boxes, or inside Wispr Free itself. Some apps also draw their own text boxes, and Wispr Free can't see those.

**The service switched itself off.**
Some phones do this, mainly vivo and iQOO. Open Wispr Free and tap **Turn on the service**. Then go through the [vivo and iQOO steps](#vivo-and-iqoo-phones). They may not stop it completely.

**My text was copied instead of inserted.**
Wispr Free only writes when it is sure about the place. If the text box changed while you were talking, is gone, or doesn't accept the text, your words are copied. A card shows them and says why. Press and hold in a text box, then tap **Paste**. **Copy again** on the card copies them once more. If the card says it "couldn't confirm that your text was added", check the box first, so you don't paste it twice.

**"No speech heard".**
Speak a little louder or closer to the phone. Check that no other app is using the microphone.

**My phone refuses to install an update.**
The new file may be signed by someone else. Check that it came from the [releases page](https://github.com/forked-online/wispr-free/releases).

Something else? Look at the [known limits](agent-context/KNOWN-GAPS.md), or [tell us](https://github.com/forked-online/wispr-free/issues). Please don't put private text in a report.
