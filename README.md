<div align="center">

<img src="public/logo.svg" alt="AMIYO FLOW logo" width="88">

# AMIYO FLOW

**Speak instead of typing, in any app. Your voice stays on your computer.**

[![Latest version](https://img.shields.io/github/v/release/A2004-a/amiyo-flow?label=version&color=3b82f6)](https://github.com/A2004-a/amiyo-flow/releases/latest)
[![CI](https://github.com/A2004-a/amiyo-flow/actions/workflows/ci.yml/badge.svg)](https://github.com/A2004-a/amiyo-flow/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-22c55e)](LICENSE)

[![Download for Mac](https://img.shields.io/badge/Download_for_Mac-.dmg-3b82f6?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/A2004-a/amiyo-flow/releases/latest/download/AMIYO-FLOW-Mac.dmg)
[![Download for Windows](https://img.shields.io/badge/Download_for_Windows-.exe-0ea5e9?style=for-the-badge)](https://github.com/A2004-a/amiyo-flow/releases/latest/download/AMIYO-FLOW-Windows.exe)

[All downloads](#download) · [Install](#install) · [How to use it](#how-to-use-it) · [AI improvement](#improve-your-text-with-ai-optional) · [Privacy](#privacy) · [Troubleshooting](#troubleshooting)

<img src="docs/screenshots/dashboard.jpg" alt="The AMIYO FLOW dashboard" width="900">

</div>

Press a hotkey, speak, and AMIYO FLOW types clean text into the app you're using: email, chat, documents or code. Speech recognition runs on your own computer, so it works without an internet connection.

## See the difference

| You say | AMIYO FLOW types |
|---|---|
| "So, **um**, can you send me **the** the report by **Friday, no wait**, Thursday? **I**, I need it for the client meeting." | Can you send me the report by Thursday? I need it for the client meeting. |

This runs on your computer, without an AI service. It removes slips like these and leaves ordinary sentences in your own words.

## Download

| File | For | Size |
|---|---|---|
| [**AMIYO-FLOW-Mac.dmg**](https://github.com/A2004-a/amiyo-flow/releases/latest/download/AMIYO-FLOW-Mac.dmg) | macOS 11 or newer, Apple Silicon (M1 or newer) | 62&nbsp;MB |
| [**AMIYO-FLOW-Windows.exe**](https://github.com/A2004-a/amiyo-flow/releases/latest/download/AMIYO-FLOW-Windows.exe) | Windows 10 or 11, 64-bit | 5&nbsp;MB |
| [SHA256SUMS.txt](https://github.com/A2004-a/amiyo-flow/releases/latest/download/SHA256SUMS.txt) | Checking that a download isn't damaged | 1&nbsp;KB |
| Source code: [.zip](https://github.com/A2004-a/amiyo-flow/archive/refs/heads/main.zip) or [.tar.gz](https://github.com/A2004-a/amiyo-flow/archive/refs/heads/main.tar.gz) | Building it yourself | 1.3&nbsp;MB |

These links always give you the newest version. See [what's new](https://github.com/A2004-a/amiyo-flow/releases/latest).

Speech recognition is included on Mac. On Windows, [you install it separately](#windows).

<details>
<summary><b>Speech model files (.bin)</b></summary>

The Mac app already includes Base (English). The easiest way to add another model is **Local AI Models** in the app, which downloads it for you.

| Model | Languages | Good for | Size | File |
|---|---|---|---|---|
| Tiny | English | Older computers | 31&nbsp;MB | [Download](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.en-q5_1.bin) |
| **Base** | English | Everyday dictation | 57&nbsp;MB | [Download](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en-q5_1.bin) |
| Small | English | Accents and noise, but slower | 181&nbsp;MB | [Download](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en-q5_1.bin) |
| Medium | English | More accurate than Small, but clearly slower | 514&nbsp;MB | [Download](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium.en-q5_0.bin) |
| Base | 99 languages | Quick dictation, including Hindi and Bengali | 57&nbsp;MB | [Download](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin) |
| Small | 99 languages | More accurate than Base, but slower | 181&nbsp;MB | [Download](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin) |
| Medium | 99 languages | More accurate than Small, but clearly slower | 514&nbsp;MB | [Download](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium-q5_0.bin) |
| Large v3 Turbo | 99 languages | The strongest multilingual model, for fast computers | 547&nbsp;MB | [Download](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin) |
| Distil-Large v3 | English | A faster version of the Large model | 1.4&nbsp;GB | [Download](https://huggingface.co/distil-whisper/distil-large-v3-ggml/resolve/main/ggml-distil-large-v3.bin) |

</details>

## Features

- **Works across apps.** One hotkey starts dictation, and a small floating pill shows that it's listening.
- **Knows your vocabulary.** Add names and technical terms so they're heard and spelled correctly.
- **Focuses on your voice.** Words from people talking further away are mostly left out.
- **Understands corrections.** Change your mind while speaking ("Thursday, no wait, Friday") and only the final version is typed.
- **Spoken commands.** Say "new line", "question mark" or "scratch that". [See more](#things-you-can-say).
- **Snippets.** Insert text you use often by saying its name.
- **Writing styles.** Professional, Casual, Developer, Academic, AI Prompt or Raw.
- **Meeting notes.** Record longer sessions and get a summary, decisions and action items.
- **Optional AI polish.** Use your own API key from NVIDIA, OpenAI or another provider to improve the text further.

**Choose what gets cleaned up**

<img src="docs/screenshots/writing-styles.jpg" alt="Switches for filler words, stutters, self-corrections and sentence cleanup, each with an example" width="800">

**See where your text is processed**

<img src="docs/screenshots/privacy-center.jpg" alt="Privacy Center: a log showing where each step was processed" width="800">

## Install

### macOS

1. Download [AMIYO-FLOW-Mac.dmg](https://github.com/A2004-a/amiyo-flow/releases/latest/download/AMIYO-FLOW-Mac.dmg), open it and drag **AMIYO FLOW** to Applications.
2. The app isn't notarized by Apple. If macOS blocks it, go to **System Settings > Privacy & Security** and click **Open Anyway**.
3. Allow **Microphone** when asked.
4. Turn on AMIYO FLOW under **System Settings > Privacy & Security > Accessibility**, so it can type into other apps. Without this, your text is copied to the clipboard instead.

Speech recognition and an English model are included. For other languages, [add a multilingual model](#download).

> After installing a new version, macOS may ask for both permissions again. If typing stops working, remove AMIYO FLOW from the Accessibility list and add it again.

### Windows

1. Download [AMIYO-FLOW-Windows.exe](https://github.com/A2004-a/amiyo-flow/releases/latest/download/AMIYO-FLOW-Windows.exe) and run it.
2. The installer isn't signed. If Windows shows a warning, click **More info**, then **Run anyway**.
3. Install a speech engine, because the Windows version doesn't include one.

Either of these speech engines works:

- [whisper.cpp](https://github.com/ggml-org/whisper.cpp), with `whisper-cli` on your PATH
- Python with [faster-whisper](https://github.com/SYSTRAN/faster-whisper): `pip install faster-whisper`

## How to use it

1. Click where you want the text to go.
2. Press <kbd>Ctrl</kbd> + <kbd>Space</kbd> and speak.
3. Press <kbd>Ctrl</kbd> + <kbd>Space</kbd> again to finish, or stop talking and it finishes by itself after a short pause.

You can change the hotkey and the length of the pause in **Settings**.

### Things you can say

| Say | You get |
|---|---|
| "Send it on Monday, no wait, Tuesday" | Send it on Tuesday. |
| "Can we meet at five? No, no. I mean at six." | Can we meet at six? |
| "Fix the bug in main dot py" | Fix the bug in main.py. |
| "Meet me at five, scratch that, meet me at six" | Meet me at six. |
| "Is it ready question mark" | Is it ready? |
| "Dear Sam comma new line thanks for your help" | Dear Sam,<br>Thanks for your help. |
| "This is the first point new paragraph this is the second point" | Two paragraphs |
| "Insert snippet signature" | Your saved signature |
| "As an email: the report is ready" | An email with a subject, greeting and signature |

## Improve your text with AI (optional)

Without a key, text is cleaned up by rules on your computer. To have an AI model improve it as well:

1. Open **Cloud Providers** and choose a provider.
2. Paste your API key and save it. The app tests the key first.
3. **Improve my text with AI** turns on. Switch it off at any time.

<img src="docs/screenshots/cloud-providers.jpg" alt="Cloud Providers: the AI switch and API key boxes" width="700">

Supported providers: NVIDIA, OpenAI (ChatGPT), Claude, Gemini, DeepSeek, Groq, OpenRouter, Mistral, Together, Fireworks and any OpenAI-compatible endpoint. The provider may charge you for use. If it's slow or unavailable, you get the text cleaned up on your computer instead. You can also use a local [Ollama](https://ollama.com) model, chosen in **AI Router**.

## Accuracy and speed

Version 1.1.6 with the built-in English model, on an Apple Silicon Mac:

| Condition | Words wrong |
|---|---|
| Clear or quiet voice | 1.4–1.9% |
| Fan noise | 2.4–2.8% |
| Other people talking nearby | 1.6–2.3% |
| Other people talking loudly nearby | 3.5–9.2% |
| Long pause in the middle of a sentence | 2.8–4.0% |

Each range covers two sets of sentences, 319 in total, spoken by eight computer voices. Results with real voices, accents and microphones will differ. None of the recordings was cut off early. A typical sentence takes about 0.1 seconds to recognise, or longer when the app listens twice. To run a smaller test yourself on a Mac:

```bash
sh scripts/fetch-model.sh
cargo run --release --example accuracy --manifest-path src-tauri/Cargo.toml
```

For fewer mistakes, speak close to the microphone, add names to the **Dictionary**, or download a larger model on the **Local AI Models** page. Larger models are slower.

## Privacy

- With the default settings, your audio and text are processed on your computer, and recordings aren't kept.
- History, dictionary and settings are stored in a local database, which you can clear in the Privacy Center.
- If you add an API key, your dictated text and dictionary words are sent to that provider to be improved. Your voice stays on your computer unless you choose Cloud or Hybrid mode in AI Router. You can turn this off in Cloud Providers. API keys are stored in the macOS Keychain or Windows Credential Manager.
- Downloading extra speech models needs an internet connection.

## Troubleshooting

| Problem | What to do |
|---|---|
| Text is copied but not typed (Mac) | Turn on AMIYO FLOW under **System Settings > Privacy & Security > Accessibility**. If it's already on, remove it, add it again and restart the app. |
| Nothing is recorded | Allow the microphone in your system's privacy settings, and check the chosen microphone in **Settings**. |
| The hotkey does nothing | Another app may be using it. Choose a different one in **Settings**. |
| Names are spelled wrong | Add them to the **Dictionary**. |
| It stops before you finish | Choose a longer pause in **Settings**. |

## Build from source

You need [Node.js](https://nodejs.org) 20 or newer and stable [Rust](https://rustup.rs). On macOS, also install Xcode and [CMake](https://cmake.org). On Windows, also install the Visual Studio C++ Build Tools.

```bash
git clone https://github.com/A2004-a/amiyo-flow.git
cd amiyo-flow
npm install
```

| Task | Command |
|---|---|
| Build the macOS app and .dmg | `npm run build:mac` |
| Build the Windows installer | `npm run tauri build -- --bundles nsis` |
| Run in development | `npm run tauri dev` |
| Test the interface | `npm test` |
| Test the backend | `cargo test --manifest-path src-tauri/Cargo.toml` |

`build:mac` downloads the 60 MB speech model the first time. On a Mac, run `sh scripts/fetch-model.sh` once before using the development or backend test commands. Installers are written to `src-tauri/target/release/bundle/`.

To publish a new version, create a draft release with a tag such as `v1.2.0`, then run **Release files** from the repository's **Actions** tab with that tag. It builds both installers, tests them and attaches them to the draft.

<details>
<summary>Project layout</summary>

| Folder | Contents |
|---|---|
| `src/` | Interface: React, TypeScript, Tailwind CSS, Zustand |
| `src-tauri/src/audio/` | Microphone recording and speech detection |
| `src-tauri/src/stt/` | Speech recognition |
| `src-tauri/src/ai/` | Text cleanup, Ollama and cloud providers |
| `src-tauri/src/input/` | Typing into other apps |
| `src-tauri/src/security/` | API key storage and the network log |
| `src-tauri/src/db/` | Local SQLite database |
| `src-tauri/tests/` | Backend tests |
| `scripts/` | Speech model download |
| `docs/` | [Architecture](docs/ARCHITECTURE.md) and [quality report](docs/QUALITY_REPORT.md) |
| `.github/workflows/` | Automatic tests and release builds |

</details>

## Contributing

Found a bug or have an idea? [Open an issue](https://github.com/A2004-a/amiyo-flow/issues/new/choose). Please read [AGENTS.md](AGENTS.md) for the project rules before sending a change.

## License

[MIT](LICENSE)
