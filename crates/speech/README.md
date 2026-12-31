# speech (`learning_skills_speech`)

Dictation with Apple's speech recognition or with Whisper, and with it recording, playing a recording and speaking a text aloud. **macOS only**; on other systems every entry point returns `SpeechError::Unsupported`.

**Never depends on:** any other crate of ours.

**Main types and functions**

- `Recognizer::start(locale, on_device)`: dictation; the words arrive as `Transcript`s on a channel.
- `Recognizer::start_whisper(locale, folder)`: the same with Whisper (`src/whisper.rs` says how it follows live speech). `whisper_state(folder)`: whether its files are there and whole (`src/whisper_files.rs`, with their sizes and sums).
- `Recorder`, `Player`: recording into a file and playing one.
- `Speaker`: speaking a text aloud.
- `request_authorization`: asks macOS for the microphone and speech permissions.

`build.rs` compiles `swift/Analyzer.swift` (Apple's newer SpeechAnalyzer) with `swiftc`. If `swiftc` is missing or fails, the crate builds without it and says so in a warning.

Whisper is whisper.cpp, through the crate `whisper-rs`, and needs `cmake` to build (`.cargo/config.toml` holds its settings). Its models aren't in the repository; the app looks in `whisper/` in its data folder for:

- `ggml-large-v3-turbo.bin` (1.6 GB), or else `ggml-large-v3-q5_0.bin` (1.1 GB, slower), from <https://huggingface.co/ggerganov/whisper.cpp>;
- `ggml-silero-v6.2.0.bin` (0.9 MB), the voice detector, from <https://huggingface.co/ggml-org/whisper-vad>.

The app must run as a `.app` whose Info.plist has `NSMicrophoneUsageDescription` and `NSSpeechRecognitionUsageDescription` (`scripts/bundle.sh`).

**Tests**

```sh
cargo test -p learning_skills_speech
# Whisper itself, on a 16 kHz mono WAV, as it would come from the mic:
LSK_WHISPER=<models> LSK_WHISPER_WAV=<file> LSK_WHISPER_LANG=nl cargo test -p learning_skills_speech real_whisper -- --ignored --nocapture
scripts/test-speech-fallback.sh      # builds and tests it with and without swiftc
```
