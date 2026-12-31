# Building Limaci for Mac

You need a Mac with:

- **Xcode**, the full app and not only the command line tools. `xcode-select` must point at it: `sudo xcode-select -s /Applications/Xcode.app`. If the Metal toolchain is missing, `xcodebuild -downloadComponent metaltoolchain` installs it.
- **CMake**: `brew install cmake`. It builds whisper.cpp, which turns speech into text.
- **Rust**, a current stable version, from [rustup.rs](https://rustup.rs). The app is built with Rust 1.100.0.

```sh
git clone https://github.com/fialy/limaci.git
cd limaci
cargo run --locked       # the first build downloads the packages and takes a while
```

Good to know:

- **Your notes** are in one folder on your Mac: `~/Library/Application Support/learning-skills-app/`. To back up, close the app and copy the whole folder. The tests never open it. An app you build uses the same folder as the Limaci you downloaded. Only one of them can be open at a time.
- **The microphone and the camera** only work in an app bundle. `scripts/bundle.sh` builds one and opens it.
- **`scripts/release.sh`** makes an app and a `.dmg` that work on the Mac that built them. They aren't signed with a Developer ID, so other Macs refuse them.

## What works today

- **The code here is the code of the version you can [download](https://limaci.com/download).** The version number is in `Cargo.toml`. Some comments, and the links that open the app, still have its earlier name, Robora.
- **Only the Mac app is here.** The iPhone app and the server are not part of this repository.
- **New accounts aren't open yet.** So you can't sync through our server yet. The iPhone app isn't out either, so there is no iPhone to sync with. Notes and the AI work without an account.
- **The download is for Macs with Apple silicon** (M1 or later). A build of your own is for the kind of Mac you build it on. We have only built and run the app on macOS 27 with Apple silicon, never on a Mac with an Intel chip.

## Which AI gets your text

You can write, practise and search without any AI. If you want one, the Mac app works with one you set up yourself:

- **[Claude Code](https://claude.com/claude-code)**, under your own account. What you ask, and the notes it reads to answer, go to Anthropic.
- **[Ollama](https://ollama.com)**, which runs a model on your Mac, and your text stays there. With one of Ollama's cloud models, or Ollama on another computer, your text leaves your Mac.
- **[OpenRouter](https://openrouter.ai)**, with a key you make there. What you ask, and the notes it reads to answer, go to OpenRouter and from there to the company that runs the model. OpenRouter bills you for what you use. The key stays in your Mac's Keychain.
- **Another AI program on your Mac**, such as LM Studio or llama.cpp. Your questions and notes go to that program.

The AI can also search the web, if you turn that on in Settings; it is off at first. Claude Code's searches go to Anthropic, and searches for pictures go to Wikimedia Commons, whichever AI you use. A search can contain words from your notes.

Limaci is an independent app. The companies named here didn't make it and don't endorse it.

## What is where in the code

The app is written in Rust, on [GPUI](https://crates.io/crates/gpui).

| Folder | What is in it |
|---|---|
| `src/` | The Mac app. |
| `crates/core` | The data model, the editor's logic and Markdown. |
| `crates/store` | The SQLite storage, its change log, and pictures and files on disk. |
| `crates/sync`, `crates/hub`, `crates/net` | Sync rounds and the merge, the log of changes, and the connection between devices. |
| `crates/engine` | Note operations and sync, without the screen. |
| `crates/requests` | The one way a request is sent. |
| `crates/agent` | The tools the app gives the AI assistant. |
| `crates/packs` | A note and the notes under it, as a zip of Markdown and pictures. |
| `crates/pictures` | Pictures scaled down for the screen. |
| `crates/camera`, `crates/speech`, `crates/pdf`, `crates/video`, `crates/lesson` | The camera, dictation, export as PDF, the YouTube player, and saved pages. |
| `scripts/`, `tests/` | Build and release scripts, and tests that start the built app. |
| `assets/`, `design/` | Icons, and how the app icon is drawn. |

`cargo test --workspace` runs the tests. Some comments point at internal design notes that aren't in this repository.

## Taking part

Bug reports and ideas are welcome in [Issues](https://github.com/fialy/limaci/issues). Code contributions aren't taken yet. Report a security problem privately, as [SECURITY.md](SECURITY.md) describes.

## Licence

The Mac app and the crates it is built from are open source under the GNU General Public License, version 3 or later: see [LICENSE](LICENSE). Code, icons and fonts from other projects keep their own licences: see [THIRD_PARTY.md](THIRD_PARTY.md).

The licence doesn't cover the names "Limaci" and "Robora", the snail, the app icon, or Google's "G" in `assets/brands/`.
