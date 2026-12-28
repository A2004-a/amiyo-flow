# AMIYO FLOW — PERMANENT ENGINEERING & ARCHITECTURAL RULES (AGENTS.md)

## 1. CORE MISSION & NON-NEGOTIABLE DIRECTIVES

AMIYO FLOW is a commercial-grade, universal AI voice typing desktop application engineered for **100% ON-DEVICE LOCAL EXECUTION**.

### STRICT RULES:
1. **Zero External AI Cloud APIs**:
   - Under no circumstances shall the application make calls to OpenAI, Claude, Gemini, Groq, Deepgram, or any remote speech-to-text / LLM service for normal dictation functionality.
   - Exception, requested by the owner: after the user adds an API key, dictated text (never audio) may be sent to that provider to improve it. It must be easy to turn off, and the local text is used if it fails.
   - Core speech recognition must run locally via `whisper.cpp` / local quantized models.
   - Core text intelligence must run locally via `llama.cpp` / local quantized GGUF models and local rule-based heuristic intelligence.
   - Core voice activity detection must run locally via local Silero VAD / adaptive energy-spectral VAD.
2. **Offline-First Resilience**:
   - The application must function with 100% feature completeness when the physical network adapter is disconnected.
   - Network calls are strictly restricted to explicit, user-initiated local model downloads (from official repositories such as Hugging Face / ggerganov) or application update checks.
   - Zero telemetry, zero analytics tracking, and zero hidden network requests.
3. **Universal OS Text Injection**:
   - The application must insert text into any active external window at the current cursor position outside its own window.
   - Windows: Win32 native `SendInput` Unicode dispatch with clipboard fallback and pre/post clipboard preservation.
   - macOS: Native Accessibility / CoreGraphics synthetic key event dispatch.
4. **Resource & Memory Budget**:
   - Target devices include 8 GB RAM machines (M1 MacBook Air, standard Windows 10/11 laptops).
   - CPU inference with SIMD / AVX2 on x64, Metal acceleration on Apple Silicon.
   - Lazy model loading, on-demand memory deallocation, and staged inference to prevent simultaneous OOM memory exhaustion.
5. **Integrity & Verification**:
   - Never claim a feature is working without automated or documented test evidence.
   - Maintain the feature registry in `docs/QUALITY_REPORT.md`, covering all 124 features (F001–F124).
   - Track every defect in `docs/QUALITY_REPORT.md` with root cause, reproduction, and verified fix.
   - Never leave non-functional buttons, fake data, or unhandled errors.

---

## 2. REPOSITORY & DIRECTORY CONVENTIONS

```
amiyo-flow/
├── README.md                  # Download, setup and usage
├── AGENTS.md                  # Project rules (this file)
├── .github/                   # Issue forms, tests on every push, release builds
├── docs/
│   ├── ARCHITECTURE.md        # System design
│   ├── QUALITY_REPORT.md      # Features, tests, bugs and changelog
│   └── screenshots/           # Pictures used in the README
├── public/                    # App logo
├── scripts/fetch-model.sh     # Downloads the speech model bundled with the Mac app
├── src/                       # Interface (React, TypeScript, Tailwind)
│   ├── components/            # Title bar, sidebar, pill, visualizer
│   ├── pages/                 # One file per screen
│   ├── stores/                # Zustand state
│   ├── lib/                   # Calls to the backend, with a browser preview fallback
│   ├── types/                 # Shared types
│   └── test/                  # Interface tests
└── src-tauri/                 # Native app (Rust, Tauri 2)
    ├── src/
    │   ├── lib.rs             # Setup, tray, hotkey, single instance
    │   ├── commands.rs        # Commands the interface can call
    │   ├── audio/             # Recording, resampling, speech detection
    │   ├── stt/               # Speech recognition and model downloads
    │   ├── ai/                # Text cleanup, Ollama and cloud providers
    │   ├── input/             # Typing into other apps
    │   ├── security/          # API key storage and network log
    │   └── db/                # Local database
    ├── examples/accuracy.rs   # Accuracy and speed test
    ├── tests/                 # Backend tests
    └── tauri.conf.json        # App and window settings
```

Installers are never committed. They are built by `.github/workflows/release.yml` and published on GitHub Releases. Keep local copies in `release/`, which git ignores.

---

## 3. FEATURE VERIFICATION PROTOCOL

For every feature $F_{xxx}$:
1. **INSPECT**: Read existing code, identify dependencies and potential regressions.
2. **ACCEPTANCE CRITERIA**: Establish strict measurable conditions.
3. **IMPLEMENT**: Author complete native and frontend implementation.
4. **STATIC AUDIT**: Run `cargo check`, `npm run build`, and ESLint.
5. **AUTOMATED TEST**: Execute unit tests (`cargo test`, `npm test`).
6. **BUG DETECTION & FIX**: Assign unique Bug ID, fix root cause, verify.
7. **VERIFY & DOCUMENT**: Update the feature, test and changelog sections of `docs/QUALITY_REPORT.md`.
