# Meetily Translate for macOS

This independent build of Meetily Community 0.5.1 translates saved Spanish meeting text into English on demand. The two languages stay linked to the same recording. It does not translate live captions.

## Start a meeting

1. Start [Ollama](https://ollama.com/) on this Mac. Check `ollama list` for the local model `qwen3.5:9b`. If it is missing, `ollama pull qwen3.5:9b` downloads it. The app never pulls the translation model automatically.
2. Open **Meetily Translate**. Finish its separate setup. Recording requires its own macOS permissions. For local processing, select **Whisper** and **Spanish** for transcription and **Built-in AI** for summaries. This build selects Whisper large-v3-q5_0 on setup when those weights are already in its models folder.
3. Record a new meeting or use **Import Audio** on a copy of a Spanish recording. If the import action is hidden, enable **Import Audio & Retranscribe** in Beta Features. Keep the Spanish transcription. Save your edits before translating.
4. Open the saved meeting and choose **Translate to English** from the transcript or summary. Choose **Both**, **Transcript** or **Summary**, then start translation. Keep the app running. Cancel and start again to resume completed batches from the same source.
5. Choose **English** or **Both** to read. Select an English turn to seek to the same point in the recording, then press play. **Spanish** returns to the original meeting. Switch between the transcript and summary in the translation panel.
6. **Copy English** copies the selected document. **Export bilingual** writes available documents to a Markdown file you choose, including offscreen turns. Treat that file and the clipboard as meeting data.

### Summaries and edits

- For an existing Spanish summary, Qwen3.5 9B translates the saved version, including edits. BlockNote content takes priority over generated Markdown. The reader also supports legacy sections. The read-only English copy uses Markdown for headings, nested lists, links and task states. Rich editor styling and custom blocks can lose detail.
- If the summary is already in English, the app reuses it. Language detection is approximate, especially for short or mixed-language notes. If there is no saved summary, **Generate English summary** opens a separate confirmation for Meetily’s local **Built-in AI**. This creates the meeting’s original summary directly in English. To keep both languages, generate and save a Spanish summary first.
- **Out of date** marks a translation whose saved source has changed. Refresh it after saving. Each successful document replaces its prior translation in one transaction. A failed refresh keeps the previous copy. Deleting an English translation leaves the original in place. Deleting the meeting also removes translations and partial batches.
- Check names, deadlines, negation, amounts and uncertain commitments against the Spanish. Review markers are heuristic. An unmarked line can still be wrong.

## Storage and model boundaries

The application ID is `com.dnldcs.meetily-translate`. Its library, models and logs are under `~/Library/Application Support/com.dnldcs.meetily-translate/` and its default recording folder is `~/Movies/meetily-translate-recordings/`. It starts with a new library. Keep those paths separate from your original Meetily folders. A copied database can contain absolute paths to the original recordings. Automatic legacy import, upstream updates and analytics are disabled in this build.

Translation uses [Ollama structured output](https://docs.ollama.com/capabilities/structured-outputs) at `127.0.0.1:11434`. It checks local model metadata, rejects remote models and disables redirects and proxies. There is no translation fallback to another provider. If Ollama is unavailable, start it, verify the exact model tag and retry. Meetily’s normal transcription and summary tools have independent provider settings.

The worker reads all saved turns from SQLite in order, batches up to eight pieces or 1,800 characters, and pauses between batches while recording. It checks model output for ordered IDs, nonempty translations and protected literals. It saves partial batches in `translation_checkpoints` and completed views in `translation_documents`. Each view contains the Spanish snapshot and English text. The worker rechecks the source fingerprint before publishing. It never rewrites the original transcript, audio or saved summary.

## Build on Apple silicon

Use full Xcode with first launch completed, Rust, CMake, Node 22 and pnpm 9.15.9. See [the upstream build guide](BUILDING.md) for prerequisites. The native build stages FFmpeg if its sidecar is missing. Build the helper in its own target directory to avoid a Cargo output directory colliding with the sidecar.

From the repository root, with the tools on your PATH, run

```sh
export CMAKE_DISABLE_FIND_PACKAGE_OpenSSL=TRUE
export CARGO_TARGET_DIR="$PWD/target/xcode"
CARGO_TARGET_DIR="$PWD/target/helper-tools" cargo build --locked --release -p llama-helper --features metal
mkdir -p frontend/src-tauri/binaries
cp target/helper-tools/release/llama-helper frontend/src-tauri/binaries/llama-helper-aarch64-apple-darwin
cd frontend
pnpm install --frozen-lockfile
pnpm exec tauri build --bundles app --ci
cd ..
codesign --verify --strict --deep "$CARGO_TARGET_DIR/release/bundle/macos/Meetily Translate.app"
```

The local app bundle is under `target/xcode/release/bundle/macos/`. A local ad hoc signature does not provide Apple notarization. Do not distribute the bundled application as an official Meetily release.

## Verify

From the repository root, with the same build environment and Bun available, run

```sh
(cd frontend && pnpm exec tsc --noEmit --incremental false && bun test)
cargo test --locked --release -p meetily --lib translation:: -- --test-threads=1
# Include the live local-model checks on synthetic text.
cargo test --locked --release -p meetily --lib translation:: -- --include-ignored --test-threads=1
# Optional scale check using repeated synthetic turns, with no real recordings.
MEETILY_TEST_CYCLES=37 cargo test --locked --release -p meetily --lib local_spanish_acceptance_set -- --ignored --nocapture
```

For a desktop smoke test, use a disposable Spanish recording. Save a Spanish summary, edit one fact, and translate both documents. Reopen the meeting, compare the edit and task states in both languages, seek to the first and last turns, and export Markdown. Edit the source and check the stale warning. Delete the English copy and confirm the Spanish remains.
