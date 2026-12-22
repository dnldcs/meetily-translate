# Meetily Translate

**Spanish → English for saved meeting transcripts and summaries, running locally on macOS.**

[Meetily Translate](https://github.com/dnldcs/meetily-translate) is an independent fork of [Meetily Community 0.5.1](#credits-and-license). It adds on-demand translation after a meeting and uses [Qwen3.5 9B](https://ollama.com/library/qwen3.5:9b) through [Ollama](https://ollama.com/download/mac) to create a read-only English copy of your saved text. Your Spanish originals stay intact, and you don’t need the recording to translate them.

> **[Download Meetily Translate 0.5.1 for Apple silicon (.dmg)](https://github.com/dnldcs/meetily-translate/releases/download/v0.5.1-translate.1/Meetily-Translate-0.5.1-arm64.dmg)**<br>
> macOS 14.2 or later · 42.8 MiB · [Release notes and SHA-256](https://github.com/dnldcs/meetily-translate/releases/tag/v0.5.1-translate.1)<br>
> [Install the app](#install-the-app) · [Translate a meeting](#translate-a-meeting) · [Build from source](#build-on-apple-silicon)

## Install the app

1. Download the **[Apple silicon DMG](https://github.com/dnldcs/meetily-translate/releases/download/v0.5.1-translate.1/Meetily-Translate-0.5.1-arm64.dmg)**. Choose the `.dmg` file if you’re browsing GitHub Releases. The source archives are for developers.
2. Open the disk image, drag **Meetily Translate** into **Applications**, then eject the image. You can keep the original Meetily installed. Each app has a [separate meeting library](#separate-library).
3. Open **Meetily Translate** from **Applications**. Finish setup and grant recording permissions when prompted.
4. For translation, [install Ollama](https://ollama.com/download/mac) and download `qwen3.5:9b` as described [below](#translate-a-meeting). Ollama and the AI models are separate downloads. You don’t need Xcode or any build tools.

**First launch on macOS.** This independent release uses an ad hoc signature and has no Apple notarization. If macOS can’t verify the developer, check the download against the [release checksum](https://github.com/dnldcs/meetily-translate/releases/tag/v0.5.1-translate.1). Only if you trust the app, follow [Apple’s instructions](https://support.apple.com/en-us/102445) for **System Settings → Privacy & Security → Open Anyway** after the first launch attempt.

To check a download saved in your Downloads folder, run this in Terminal and compare the result with the SHA-256 on the release page.

```sh
shasum -a 256 ~/Downloads/Meetily-Translate-0.5.1-arm64.dmg
```

## What changed

| Feature | What you can do |
| --- | --- |
| Bilingual transcript | Read English below each Spanish turn. Select an English turn to seek to the same point in the recording. Timestamps and existing speaker labels stay attached. |
| Saved summaries | Translate your edited Spanish notes, including headings, nested lists and checked tasks. A summary detected as English is reused. |
| Editing and recovery | Cancel and resume from the last saved batch. After an edit, **Out of date** marks the earlier translation. Refresh it or delete just the English copy. |
| Copy and export | **Copy English** copies the selected document. **Export bilingual** saves the available transcript and summary as Markdown, including turns outside the visible page. |

**Example in bilingual view**

> **02:15**<br>
> Ana enviará el informe antes del viernes.<br>
> Ana will send the report before Friday.

## Translate a meeting

1. **Start Ollama.** [Install Ollama for macOS](https://ollama.com/download/mac), open it and leave it running. In Terminal, run `ollama list`. If `qwen3.5:9b` is missing, run `ollama pull qwen3.5:9b` once.
2. **Set up Meetily Translate.** Under **Settings → Transcription**, select **Local Whisper** and download a multilingual model such as **Large V3 Compressed** if needed. Choose **Spanish** as the spoken language. For local summaries, select **Built-in AI** under **Settings → Summary**.
3. **Record or import.** Record a meeting or use **Import Audio** with a copy of a Spanish recording. If the button is hidden, enable **Settings → Beta → Import Audio & Retranscribe**.
4. **Translate the saved text.** For bilingual notes, choose Spanish as the summary language, generate the summary and save any edits first. Click **Translate to English** in either panel. Choose **Transcript**, **Summary** or **Both**, then click **Translate to English** again to start.
5. **Review the result.** Switch between **Transcript** and **Summary**. Choose **English** to read the translation, **Both** to compare languages, or **Spanish** to return to the original meeting. Check names, amounts, dates and decisions against the original, especially where **Review translation** appears.

**Only need English notes?** If no summary exists, open the **Summary** tab in the translation panel and choose **Generate English summary**. Meetily’s local Built-in AI writes new notes from the transcript. Qwen3.5 9B handles translation of existing notes.

## How it works

The [translation panel](frontend/src/components/MeetingDetails/TranslationPanel.tsx) starts a [Rust worker](frontend/src-tauri/src/translation) through Tauri.

1. The worker reads all saved turns in order from SQLite. For summaries, it prefers saved BlockNote edits and can also read Markdown and older section formats.
2. It sends text to Ollama at `127.0.0.1:11434` in batches of up to eight pieces and 1,800 characters. It checks the local model, disables proxies and redirects, and uses [structured output](https://docs.ollama.com/capabilities/structured-outputs) to match each translation to its source. There is no cloud fallback for translation.
3. It checks that each item appears once, in order, with protected values such as email addresses and ticket IDs intact. It saves progress locally. Before replacing an English document, it verifies that the source is unchanged. A failed refresh leaves the previous translation available.

If Ollama stops, restart it and choose **Retry translation**. The worker pauses between batches during recording. Other Meetily features have their own provider settings, so check those separately if you want all processing to stay local.

## Separate library

Meetily Translate can run alongside Meetily. It starts with an empty library. Automatic imports from older installations, upstream updates and analytics are disabled. Recording requires separate macOS permissions.

| macOS location | Default path |
| --- | --- |
| App data, database, logs and models | `~/Library/Application Support/com.dnldcs.meetily-translate/` |
| Recordings | `~/Movies/meetily-translate-recordings/` |

**Moving an existing meeting?** Importing audio creates a new transcript. It does not bring over your previous edits or summary. Keep the two libraries separate. Copying a database directly can leave it pointing to the original recordings.

## Build on Apple silicon

A normal clone checks out `main` with translation included. For an optional source build, use full Xcode with first launch completed, Rust and Cargo, CMake, Node.js 22 and pnpm 9.15.9. Run these commands in Terminal to build the local summary helper and desktop app. The build downloads FFmpeg if the required binary is missing. The published DMG uses a standalone FFmpeg 8.1.4 build. Its source, build commands and license are in the disk image’s **Licenses** folder.

```sh
(
  set -e
  git clone https://github.com/dnldcs/meetily-translate.git
  cd meetily-translate

  export CMAKE_DISABLE_FIND_PACKAGE_OpenSSL=TRUE
  export CARGO_TARGET_DIR="$PWD/target/xcode"
  CARGO_TARGET_DIR="$PWD/target/helper-tools" cargo build --locked --release -p llama-helper --features metal
  mkdir -p frontend/src-tauri/binaries
  cp target/helper-tools/release/llama-helper frontend/src-tauri/binaries/llama-helper-aarch64-apple-darwin

  cd frontend
  pnpm install --frozen-lockfile
  pnpm exec tauri build --bundles app --ci
  open "$CARGO_TARGET_DIR/release/bundle/macos/"
)
```

Drag **Meetily Translate.app** from the folder that opens into **Applications**. This build uses a local ad hoc signature and has no Apple notarization. See the [build and test guide](docs/TRANSLATION.md) for verification commands and a sample workflow.

## Credits and license

**Original project.** Zackriya Solutions and its contributors created Meetily Community. The [original Meetily website](https://meetily.ai) and [upstream GitHub repository](https://github.com/Zackriya-Solutions/meetily) belong to that project.

**This fork.** [dnldcs/meetily-translate](https://github.com/dnldcs/meetily-translate) adds local Spanish-to-English translation. Its [releases](https://github.com/dnldcs/meetily-translate/releases) are maintained independently.

Meetily Translate is distributed under the [MIT license](LICENSE.md). Thanks to the whisper.cpp, Screenpipe and transcribe-rs contributors, NVIDIA for Parakeet, and istupakov for the ONNX conversion.
