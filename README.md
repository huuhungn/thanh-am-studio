# Vang

Paste Vietnamese text, press play, and Vang reads it aloud. It also writes down what is said in a
recording. Everything runs on the CPU of your Windows PC; nothing is sent to a cloud service.

*Vang* is Vietnamese for "to ring out". The app was named Thanh Âm Studio until 1.0.32; an update keeps
your projects, voices and downloaded models.

![Vang reading a short story: the word being spoken is marked in yellow, with one play button and one save button below](docs/vang.png)

- **Read.** 25 preset voices, or your own cloned voice, made on the voices page from up to 20 recordings, files or the microphone, and carried to another computer as one file. Paste text or open TXT, Word, PDF, EPUB, SRT or VTT (a book keeps its chapters); the word
  being read lights up in the text. Save as MP3, WAV, M4A, FLAC, Opus, an M4B audiobook with chapters, or an MP4 video
  with the words on screen, each lit as it is said (9:16, 16:9 or 1:1). Vang reads each sentence several times and keeps the
  best reading, or reads once when it has to be quick.
- **Read anywhere.** Select text in any other application, press `Ctrl+Alt+G`, and Vang reads it. Press it again to stop. Vang can wait beside the clock for it, from the moment Windows starts.
  The key can be changed or turned off in the settings.
- **Transcribe.** Audio or video to text, with speakers told apart. Vietnamese is heard twice, and the words it is unsure of are marked. Save as TXT, SRT or VTT, or have it
  read back in other voices.
- **Adjust, when you need to.** One voice per speaker, takes to compare, trim, fades, pauses, a pronunciation
  dictionary, and dubbing at subtitle times over the source video's own background.

![The voices page: one voice on stage speaking, beside the preset voices by region and the user's own](docs/voices.png)

Original source is Apache-2.0.

## Install

Download the installer from the GitHub release page and run it (per-user install, no
administrator rights). It includes its own Python runtime and FFmpeg, so nothing else is
needed. The first time you read or transcribe, the app offers the model it needs (VieNeu v3
Turbo for TTS ≈ 640 MB, Whisper Small ≈ 490 MB or Whisper Large v3 Turbo ≈ 1.6 GB for STT).
After that the app works offline. Installers are not code-signed, so SmartScreen may warn
(see [Code signing policy](#code-signing-policy)).

From 1.0.11 the app updates itself: it checks GitHub for a newer release, downloads it in the
background, verifies its signature and installs it when you close the window (projects, takes and
models are kept). A download that was cut off continues where it ended, a connection billed by
volume is asked about first, and from 2.3.0 on an update whose Python and FFmpeg did not change
is about 20 MB instead of 220. **Cài đặt → Cập nhật** shows the state, turns the automatic
check off or checks on request. Versions
1.0.10 and older have no updater, so install 1.0.11 from the release page once.

## Models and preset voices

Models are downloaded from their original publishers and keep their licences (VieNeu v3 Turbo and
the MOSS audio tokenizer: Apache-2.0; faster-whisper conversions: MIT; pyannote segmentation-3.0:
MIT; 3D-Speaker CAM++: Apache-2.0; VietASR zipformer: Apache-2.0; viet-asr: Apache-2.0; VinAI PhoWhisper-small: BSD-3-Clause).
The PhoWhisper weights in the pack "Nghe so bản đọc" do not come from VinAI's page, which asks for a login: they are the int8 conversion
[mrdoanit/PhoWhisper-small-ct2-int8](https://huggingface.co/mrdoanit/PhoWhisper-small-ct2-int8) of another user of Hugging Face, which our own
conversion of VinAI's weights reproduces byte for byte; the app checks the SHA-256 of every file, so that page cannot change what is installed. Should either page go away, packs that are installed go on working,
a new installation of this pack fails with a message, and everything else, the careful way included, reads every sentence once as it does without the pack;
a later release then has to name another source. The preset voices come with the VieNeu model. Its model card
at the revision the app pins
([pnnbao-ump/VieNeu-TTS-v3-Turbo@61b85e3](https://huggingface.co/pnnbao-ump/VieNeu-TTS-v3-Turbo/blob/61b85e3d937fbbacb387714180e8182823512523/README.md),
"Usage Rights & Licensing FAQ") states that Apache-2.0 also covers the preset voices, that audio made
with them may be used commercially, and that the speakers consented; the training data is not
disclosed. Two upstream issues asking the maintainer to confirm this are still open
([pnnbao97/VieNeu-TTS#222](https://github.com/pnnbao97/VieNeu-TTS/issues/222),
[#218](https://github.com/pnnbao97/VieNeu-TTS/issues/218)). Clone only voices you have permission to use.

The optional **Tách giọng và nhạc nền (HTDemucs)** model (≈ 84 MB, not bundled; downloaded only when
you start it in the settings) separates a recording's background from its voices with PyTorch,
which the installer does not include: it runs from a separate **runtime pack** (Python, PyTorch and
Demucs) that you download once from the settings, after accepting the Intel oneMKL licence it
contains. Its code is MIT, but the licence of its weights is unclear upstream:
they were trained on MusDB-HQ, whose data is for research only, plus 800 unpublished songs
([adefossez/HTDemucs@cbc8a9b](https://huggingface.co/adefossez/HTDemucs/tree/cbc8a9b1a87023b7fd74e7b3412e6321c0eab003)).
Check that this fits your use before you download it.

## Use it from a script or an AI agent

`vang-cli.exe`, installed next to the app, does the same work without a window. The app may be open or closed; the command line uses its
models, voices and pronunciation dictionary, and never writes to its projects.

```powershell
$vang = "$env:LOCALAPPDATA\Vang\vang-cli.exe"
& $vang status
& $vang speak "Xin chào các bạn." -o hello.mp3
& $vang speak --file book.epub -o book.m4b --voice "Trúc Ly" --speed 1.1   # with the title, author and cover of the book
& $vang speak --file story.txt -o story.mp4 --shape 9:16
& $vang speak "Xin chào các bạn." -o hello.mp3 --quick   # one reading; without it a passage is read up to twelve times and the best is kept
& $vang transcribe meeting.m4a -o meeting.srt
& $vang models install vieneu-v3 --accept-license
```

`vang-cli --help` lists every option and exit code, and `--json` prints the result as JSON. An existing file is replaced only with
`--force`. `transcribe` says on standard error, and in `doubtful` of the JSON result, how many words it is unsure of and at what times;
the written file does not mark them. Windows PowerShell 5 does not pipe Vietnamese text as UTF-8: save it to a file and use `--file`.

`vang-cli mcp` serves the tools `list_voices`, `speak_to_file`, `transcribe_file` and `status` over MCP on standard input and output; it
opens no port. To add it to Claude Code or Codex:

```powershell
claude mcp add --scope user vang -- "$env:LOCALAPPDATA\Vang\vang-cli.exe" mcp
codex mcp add vang -- "$env:LOCALAPPDATA\Vang\vang-cli.exe" mcp
```

or, in an `.mcp.json` (use your own user name in the path):

```json
{"mcpServers": {"vang": {"command": "C:\\Users\\you\\AppData\\Local\\Vang\\vang-cli.exe", "args": ["mcp"]}}}
```

Every call starts the voice or transcription engine anew, and a long text or recording takes minutes: give the client a long tool
timeout (`tool_timeout_sec` in Codex) and send a text as one call instead of sentence by sentence.

## Troubleshooting

- **"Windows protected your PC" (SmartScreen).** The installer is not code-signed. Check its
  SHA-256 against `SHA256SUMS.txt` on the release page first, then choose **More info** and **Run anyway**.
- **Smart App Control blocks the installer.** Smart App Control has no per-app exception for unsigned
  programs, so the app cannot be installed while it is on, and no signed installer is planned
  (see [Code signing policy](#code-signing-policy)).
- **A model download stops.** Start it again in the settings; it resumes where it stopped and
  checks every file against its pinned digest. A `NETWORK` error means the download host was not
  reachable (a proxy or firewall); `DISK_FULL` means the drive that holds the app's data is out of space.
- **The key does not read what is selected.** An application that runs as administrator hides its selection from
  Vang. Another program may also hold the same key; the settings say so, and you can pick another one. Some
  applications only give their text through the clipboard: Vang puts back what was there, but the text may stay in
  the Windows clipboard history (Win+V) if you turned that on. Password fields are never read.
- **A job fails with `WORKER_EXIT`.** The job folder holds `worker.log`; attach it when you report
  the problem. The message names the likely cause for common crash codes (for example a CPU without
  an instruction set the engine needs, or running out of memory). TTS needs about 1.5 GB of RAM (3.1 GB with a cloned voice) on
  top of the app; 8 GB in total is the tested minimum. With about 12 GB or more the voice stays in memory (about 1.3 GB) so that
  reading begins at once; a switch in the settings, beside the reading key, turns that off.
- **Speech-to-text on a CPU without AVX** (Intel CPUs before Sandy Bridge, and many Pentium, Celeron
  and Atom models). The native engine needs AVX: its Whisper runtime (CTranslate2) stops with an
  illegal instruction (`0xC000001D`) right after the model starts loading (the open issue
  [jkawamoto/ctranslate2-rs#172](https://github.com/jkawamoto/ctranslate2-rs/issues/172) reports it;
  the open pull request [OpenNMT/CTranslate2#2166](https://github.com/OpenNMT/CTranslate2/pull/2166)
  addresses a related MKL crash on such CPUs). The app then reruns the job once on the Python engine,
  which finished it on an emulated pre-AVX CPU.

## Development

```powershell
npm install
npm test
npm run test:e2e
cargo test --manifest-path src-tauri/Cargo.toml --tests
python -m unittest discover -s worker/tests -v
# Native Rust worker (worker-rs): cargo reads rust-toolchain.toml and .cargo/config.toml from the working directory.
# Tests that need the private runtime's ONNX Runtime or model files skip when those are missing.
Push-Location worker-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
Pop-Location
./scripts/setup-runtime.ps1       # private runtime the installer bundles (no admin, no system changes)
npm run tauri dev
```

Building and verifying a release: [docs/RELEASE.md](docs/RELEASE.md). Cross-layer contract:
[docs/CONTRACT.md](docs/CONTRACT.md). Current verification status: [docs/STATUS.md](docs/STATUS.md).

## Licences and warranty

Releases are built for the maintainer's friends and family and published here because the source is
open. The app is provided as is, without warranty or liability of any kind (Apache-2.0, sections 7
and 8); use it at your own risk.

The installer includes third-party binaries under their own terms, listed in
`THIRD-PARTY-NOTICES.txt` (installed next to the app and attached to each release). The only Intel
component is Intel oneMKL (linked into CTranslate2, and into PyTorch in the downloadable separation
runtime pack), under the Intel Simplified Software
License. The installer's licence page summarises it: you may not reverse engineer, decompile,
disassemble or modify it, and Intel's warranty disclaimers and limitations of liability apply to you.
Read the full terms before you install. From 1.0.16 the runtime uses the LLVM OpenMP runtime
(Apache-2.0 WITH LLVM-exception) instead of Intel's, loaded through the project's own `libiomp5md.dll`
shim; PyAV's GPL x264 and x265 encoder libraries are replaced by the project's stubs (the app only
decodes), and the unused NVIDIA cuDNN library is left out.
Updates and silent installs (`/S`) do not show the page again; the same terms apply to what they
install.

The pronunciation dictionary in `sea_g2p.bin`, which the bundled sea-g2p package (Apache-2.0) ships
and text-to-speech reads, has no licence file of its own. The maintainer answered in
[pnnbao97/sea-g2p#26](https://github.com/pnnbao97/sea-g2p/issues/26) that its Vietnamese entries were
made with the project's own rules, with eSpeak NG only as a reference, and are distributed under
Apache-2.0. The answer does not cover the English, Thai and Indonesian entries in the same file; the
app ships the file as the package publishes it.

## Code signing policy

Installers are not Authenticode-signed, so SmartScreen warns before the first install and Smart App
Control, when it is on, blocks it. SignPath Foundation declined the project's application for free
open source code signing on 2026-11-13, because the project does not yet have the public visibility
the program asks for. A paid certificate is not planned for an app shared with friends and family.

What is signed or checkable:

- Each update package is signed with the project's own update key (minisign, through the Tauri
  updater). From 1.0.11 on, the app installs an update only when its signature matches the public
  key built into the app and names the version the update claims to be.
- Every release page lists the SHA-256 of its files in `SHA256SUMS.txt`.
- Releases are built by [the release workflow](.github/workflows/release.yml) from this repository
  and published by [@anhtahaylove](https://github.com/anhtahaylove) (maintainer) after the checks in
  [docs/RELEASE.md](docs/RELEASE.md) pass on the exact build.

## Privacy

Text, audio, projects and voice references stay on your machine. The microphone is opened only when you
press the record button for a voice sample, for at most 30 seconds, and closed when you stop, close the form
or hide the window. A recording stays in memory until you choose to use it; one you do not use is never
written to disk. The app makes two kinds of
network requests, and neither carries your content:

- **Model downloads** you start on the models page fetch pinned model files from Hugging Face
  ([privacy policy](https://huggingface.co/privacy)).
- **Update checks**, on by default: about 3 seconds after start and every 12 hours the app reads
  `latest.json` of the newest GitHub release and, when it names a newer version, downloads that
  release's signed installer from GitHub
  ([privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement)).
  GitHub sees what any download shows (IP address and the updater's user agent). Turn the
  checks off in **Model & cài đặt → Cập nhật**; **Kiểm tra ngay** there still checks once on
  request.

## Scope

v1 is TTS/STT, batch jobs, transcript editing and a compact audio edit recipe on CPU.
The microphone records voice samples only (up to 30 seconds), not dictation or longer recordings.
DAW/multitrack, VST3, MIDI, fine-tuning, cloud providers, an HTTP/MCP
server and video dubbing are out of scope. Never commit user voice references, generated audio,
models, credentials or third-party reverse-engineering evidence.
