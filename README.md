<p align="center">
  <img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="96" alt="Dizin icon">
</p>

<h1 align="center">Dizin</h1>

<p align="center">
  A file manager that understands what is inside your files, and runs entirely on your own computer.
</p>

<p align="center">
  <b>English</b> · <a href="README.tr.md">Türkçe</a>
</p>

<p align="center">
  <a href="https://github.com/Muharrem-Can/dizin-releases/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Muharrem-Can/dizin-releases?label=release"></a>
  <img alt="Platform" src="https://img.shields.io/badge/macOS-12%2B%20·%20Apple%20Silicon-black">
  <img alt="Built with" src="https://img.shields.io/badge/Tauri%20v2-Rust%20%2B%20React-orange">
  <img alt="AI" src="https://img.shields.io/badge/AI-100%25%20on--device-6b4dff">
  <img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-blue">
</p>

![Dizin search screen](docs/screenshots/search.png)

Dizin ("index" in Turkish) indexes the folders you choose, reads the text inside documents and images, and lets you find, label, question and tidy your files in plain language. Everything is computed locally by a small model bundle of about 1.6 GB. No file, query or answer ever leaves the machine.

## Contents

- [What it does](#what-it-does)
- [Install](#install)
- [How it works](#how-it-works)
- [AI profiles and models](#ai-profiles-and-models)
- [Privacy and safety](#privacy-and-safety)
- [Measured performance](#measured-performance)
- [Development](#development)
- [Repository layout](#repository-layout)
- [Status and roadmap](#status-and-roadmap)
- [Contributing](#contributing)
- [License](#license)

## What it does

**Search by meaning, not only by name.** Type `geçen ay fatura pdf` ("last month invoice pdf") and Dizin turns the time, type and category words into removable filter chips, then ranks the rest with hybrid search: full-text (SQLite FTS5) and vector similarity fused with weighted Reciprocal Rank Fusion. Turkish morphology is handled on both the index and the query side, including dotted and dotless i, and inflected dates such as `dünkü` or `2025 haziranındaki`.

**Automatic labels with a reason.** Every file gets one of 19 categories such as Invoices & Receipts, Contracts, Petitions & Letters, Screenshots or Source Code. A rule engine labels what it can from name, type and path. Only the remaining documents go to the local language model. Each AI label shows its confidence and why it was chosen, and you can always override it.

**Chat with your files.** Ask a question and get a streamed answer grounded in numbered sources that open in the preview. Dizin can summarize a single file, read long PDFs section by section, and keep a persistent conversation history.

**Questions that need arithmetic.** "What is the total of my June invoices?" is not left to the model. Dizin detects the intent (sum, count, list, largest, smallest), extracts vendor, date, total and currency from each document once, caches those facts, and does the calculation in Rust.

**Text inside images.** On macOS a small Apple Vision helper runs OCR on screenshots, scans and photos, so their text becomes searchable, embeddable and labelable.

**Organize, with an undo.** Dizin clusters similar files (HDBSCAN), asks the model only for a folder name and a justification, and shows you a move plan. Nothing happens until you approve, and every applied plan can be undone.

**Duplicates.** Finds exact copies and "version families" such as `report.pdf`, `report (1).pdf` and `report_final.pdf`.

**Your phone as a second screen.** Turn on "Connect from phone" and the same interface opens in the phone's browser over your local network. You can search, preview, chat, download and upload documents or photos. Pairing needs both the secret inside the QR code and a 6-digit code shown on the computer.

<p align="center">
  <img src="docs/screenshots/phone.png" width="260" alt="Dizin on a phone">
</p>

**Quiet in the background.** A file watcher keeps the index fresh. You can pause indexing, choose how hard the AI may work (low, balanced, high), restrict it to idle time, and pause on battery. Source code is skipped by default, bulk data folders are kept out of the AI queue, and the ignore list is yours to edit.

The interface is available in Turkish and English, in light and dark themes.

## Install

Dizin currently ships for **macOS 12 or later on Apple Silicon**.

1. Download the latest `.dmg` from [dizin-releases](https://github.com/Muharrem-Can/dizin-releases/releases/latest).
2. Drag Dizin into Applications and open it. The app is signed with a Developer ID and notarized by Apple.
3. Pick the folders to index. On first run Dizin offers to download the AI models (about 1.6 GB for the default profile), verified with SHA-256.

Updates are checked on launch and installed in one click from Settings.

Keyboard shortcuts:

| Shortcut | Action |
|---|---|
| `⌘K` | Focus search |
| `⌘1` … `⌘7` | Search, Folders, Settings, Organize, Duplicates, Undo, Chat |
| `↑` `↓` | Move selection |
| `↩` / `⌘↩` | Open file / reveal in Finder |
| `Esc` | Clear the query or close the preview |

## How it works

```mermaid
flowchart LR
  subgraph App["Dizin.app (Tauri v2)"]
    UI["React interface"]
    CMD["Tauri commands"]
    IDX["Background indexer"]
    REM["Phone service (axum, optional)"]
  end
  subgraph Core["Rust crates (dizin-*)"]
    SCAN["scan + watch"]
    EXT["extract: PDFium, Office, text, OCR"]
    DB[("SQLite: FTS5 + sqlite-vec + job queue")]
    SEARCH["hybrid search (RRF)"]
    ACT["actions: plan, apply, undo"]
  end
  LLM["llama-server sidecar<br/>127.0.0.1 only"]
  PHONE["Phone browser"]

  UI <--> CMD
  CMD --> SEARCH --> DB
  IDX --> SCAN --> EXT --> DB
  IDX -- "embed, label" --> LLM
  CMD -- "chat, cluster names" --> LLM
  CMD --> ACT
  PHONE <-- "LAN, paired device key" --> REM --> CMD
```

1. **Scan.** Chosen roots are walked in parallel, honoring `.dizinignore`, default excludes and security rules.
2. **Extract.** Text is pulled from PDF (PDFium), DOCX, PPTX, XLSX/ODS, plain text formats and images (OCR), with timeouts and panic isolation.
3. **Index.** Metadata and text go to SQLite (WAL) with an FTS5 index. This part needs no AI at all.
4. **Understand.** A job queue feeds embeddings (EmbeddingGemma) and labels (Qwen3.5) through a local `llama-server` sidecar in router mode. The sidecar stops after five idle minutes.
5. **Answer.** Search fuses FTS and vector results. Chat retrieves sources first, then asks the model to answer only from them.

The core lives in framework-independent crates. The desktop app is a thin layer on top, and the `dizin` command line tool runs the same pipeline without a UI.

## AI profiles and models

The profile is chosen automatically from installed RAM and can be changed in Settings.

| Profile | RAM | Embedding | Language model | Download |
|---|---|---|---|---|
| Klasik | any | none | none | 0 |
| Ultralite | 6 GB+ | EmbeddingGemma-300M, 256-dim | Qwen3.5-0.8B (Q4_K_M) | ~0.9 GB |
| Lite | 8 GB+ | EmbeddingGemma-300M, 256-dim | Qwen3.5-2B (Q4_K_M) | ~1.6 GB |
| Plus | 16 GB+ | EmbeddingGemma-300M, 768-dim | Qwen3.5-2B (Q4_K_M) | ~1.6 GB |

Klasik mode is also the fallback whenever the models or the sidecar are missing: metadata and full-text search keep working and nothing errors out. Model and sidecar versions have a single source of truth in [`models/manifest.json`](models/manifest.json).

## Privacy and safety

- **Local by design.** Indexing, embeddings, labels, chat and OCR all run on the device. There is no telemetry and no account.
- **Network use is limited to** downloading models and helper binaries (Hugging Face, GitHub) and checking for app updates (GitHub Releases).
- **The model never touches the file system.** It only produces schema-validated JSON. Moves and renames go through a separate actions layer, with your approval and an undo log.
- **The sidecar listens on `127.0.0.1` only**, with a per-session API key and no web UI.
- **Secrets stay out of the index.** Cloud service account keys and files containing tokens are skipped, and the content of deleted files is purged from the database.
- **Phone access is off by default** and limited to your local network. Pairing needs the QR secret and a 6-digit code (2 minutes, 5 attempts). Each device gets its own revocable key, file access is restricted to indexed roots, and destructive commands are blocked remotely.

## Measured performance

Measured on a MacBook Pro M4 Pro with 24 GB RAM. Details are in the phase reports under [`docs/`](docs).

| What | Result |
|---|---|
| First scan of 128,003 files (19.7 GB) | 5.0 s |
| Text extraction for the same 128k files | 91 s |
| Full-text search, 128k files | p95 26 ms |
| Hybrid search quality, 44 Turkish queries on 2,871 real files | hit@5 44/44, hit@1 42/44 |
| Query embedding | 22 ms |
| Files labeled by rules alone in a real Downloads folder | 81% |
| LLM label, Qwen3.5-2B, 2 parallel | 757 ms per file |
| Chat answer with sources | 1.4 s |
| OCR per image after warm-up | 0.3 to 1 s |
| HDBSCAN on 4,000 vectors of 256 dimensions | 175 ms |

## Development

Requirements: Rust (stable), Node.js with pnpm, and on macOS the Xcode command line tools for the OCR helper.

```bash
export PATH="$HOME/.cargo/bin:$PATH"
scripts/fetch-llama-server.sh          # sidecar binary and libraries
scripts/fetch-pdfium.sh                # PDFium library
pnpm --dir apps/desktop install

scripts/dev.sh app                     # run the desktop app with repo-local models and binaries
scripts/dev.sh autotest <folder>       # end-to-end check without a UI
pnpm --dir apps/desktop dev            # interface only, in the browser with mock data

cargo test --workspace --exclude dizin-desktop
cargo clippy --workspace --exclude dizin-desktop --all-targets
```

The command line tool exercises the same pipeline:

```bash
export DIZIN_BIN_DIR="$PWD/apps/desktop/src-tauri/binaries"
export DIZIN_MODELS_DIR="$PWD/models/cache"

cargo run --release -p dizin-cli -- models download --profile lite
cargo run --release -p dizin-cli -- index ~/Downloads --ai --profile lite
cargo run --release -p dizin-cli -- search "geçen ay fatura pdf"
cargo run --release -p dizin-cli -- eval --profile lite     # hit@1 / hit@5 on the fixture queries
cargo run --release -p dizin-cli -- doctor
```

Other subcommands: `watch`, `stats`, `organize`, `dupes`, `undo`, `bench`.

A signed and notarized macOS build is produced by `scripts/release-macos.sh`. It needs a Developer ID certificate, a notarytool keychain profile and the updater signing key, none of which are in the repository.

Project conventions for contributors and coding agents are in [`CLAUDE.md`](CLAUDE.md). Comments and internal docs are written in Turkish, identifiers in English.

## Repository layout

```
apps/desktop           Tauri v2 app: sidecar lifecycle, background indexer, IPC commands,
                       phone service, React + TypeScript interface (Tailwind v4, Zustand)
crates/dizin-core      categories, rule engine, profiles, Turkish text handling, paths
crates/dizin-scan      parallel scanner, ignore rules, file watcher
crates/dizin-extract   PDFium, DOCX, PPTX, XLSX, text, EXIF, OCR bridge
crates/dizin-index     SQLite schema and migrations, FTS5, sqlite-vec, job queue
crates/dizin-search    rule-based query parser and weighted RRF hybrid search
crates/dizin-models    manifest, verified downloads, llama-server sidecar lifecycle
crates/dizin-ai        OpenAI-compatible client: embed, label, name, extract, chat stream
crates/dizin-cluster   pure Rust HDBSCAN and k-means
crates/dizin-actions   plan, apply and undo for moves, renames and trash
crates/dizin-pipeline  shared orchestration used by both the CLI and the app
crates/dizin-cli       the `dizin` command
tools/dizin-ocr        Swift helper around Apple Vision
models/manifest.json   model, sidecar and PDFium versions
fixtures/              44 Turkish evaluation queries
docs/                  technical spec, phase reports (faz0 to faz5), ADRs
```

Further reading: [technical spec](docs/spec/dizin-teknik-spec.md), [architecture decisions](docs/adr), [changelog](CHANGELOG.md). These documents are in Turkish.

## Status and roadmap

Current version: **0.4.0**. Search, labeling, chat, OCR, organize, duplicates, phone access and auto-update are working on macOS.

Next:

- Access from outside the home network (Tailscale), with an HTTPS option
- Windows and Linux: builds pass in CI, runtime testing and code signing are still open. OCR is macOS only for now.
- Asking questions about a single document straight from the preview
- Technical spec v0.3

## Contributing

Issues and pull requests are welcome. Before sending a change, run the test and clippy commands above, and read [`CLAUDE.md`](CLAUDE.md) for the project rules that must not be broken, such as "the model never touches the file system" and "everything works without AI".

## License

Dizin is released under the [Apache License 2.0](LICENSE).

The llama.cpp sidecar, the PDFium library and the AI models are downloaded separately and stay under their own licenses. See [`NOTICE`](NOTICE) and the model pages linked from [`models/manifest.json`](models/manifest.json).
