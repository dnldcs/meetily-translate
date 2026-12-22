# Meetily Translate

**Spanish → English for saved meeting transcripts and summaries, running locally on macOS.**

This independent fork of [Meetily Community 0.5.1](https://github.com/Zackriya-Solutions/meetily) adds on-demand translation after a meeting. It uses [Qwen3.5 9B](https://ollama.com/library/qwen3.5:9b) through [Ollama](https://ollama.com/download/mac) to create a read-only English copy of your saved text. Your Spanish originals stay intact, and you don’t need the recording to translate them.

> **Get the modified app**<br>
> The translation code lives on [`feature/local-spanish-english`](https://github.com/dnldcs/meetily-translate/tree/feature/local-spanish-english). The `main` branch and standard Meetily downloads contain the base app.<br>
> [Build on Apple silicon](#build-on-apple-silicon) · [Translate a meeting](#translate-a-meeting) · [How it works](#how-it-works)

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

The [translation panel](https://github.com/dnldcs/meetily-translate/blob/feature/local-spanish-english/frontend/src/components/MeetingDetails/TranslationPanel.tsx) starts a [Rust worker](https://github.com/dnldcs/meetily-translate/tree/feature/local-spanish-english/frontend/src-tauri/src/translation) through Tauri.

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

Use full Xcode with first launch completed, Rust and Cargo, CMake, Node.js 22 and pnpm 9.15.9. Run these commands in Terminal to build the local summary helper and desktop app. The build downloads FFmpeg if the required binary is missing.

```sh
(
  set -e
  git clone --branch feature/local-spanish-english --single-branch https://github.com/dnldcs/meetily-translate.git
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

Drag **Meetily Translate.app** from the folder that opens into **Applications**. This build uses a local ad hoc signature and has no Apple notarization. See the [build and test guide](https://github.com/dnldcs/meetily-translate/blob/feature/local-spanish-english/docs/TRANSLATION.md) for verification commands and a sample workflow.

## Credits and license

Based on [Meetily](https://github.com/Zackriya-Solutions/meetily) by Zackriya Solutions and its contributors. Distributed under the [MIT license](LICENSE.md). Thanks to the whisper.cpp, Screenpipe and transcribe-rs contributors, NVIDIA for Parakeet, and istupakov for the ONNX conversion.
