# OpenCluely (fork)

A private AI copilot overlay for Windows. Forked from [TechyCSR/OpenCluely](https://github.com/TechyCSR/OpenCluely) (Apache-2.0), built with Tauri v2, Rust and Svelte 5.

This fork: Groq and OpenRouter first (then Gemini), Groq Whisper for voice, and a macOS build that is best effort.

## Get it (Windows 10 2004+ / Windows 11)

1. Open the [Releases page](../../releases) and download the latest `OpenCluely_*_x64-setup.exe`.
2. Install and run it. Windows SmartScreen may warn because the build is unsigned: More info, then Run anyway.
3. Open Settings, then AI Models, and paste your keys:
   - Groq: https://console.groq.com/keys (free tier)
   - OpenRouter: https://openrouter.ai/keys (the `openrouter/free` model costs nothing)
   - Gemini (optional): https://aistudio.google.com/apikey
4. Keys are stored in Windows Credential Manager. They are never written to this repo or to a config file.

Default order: Groq (`openai/gpt-oss-120b`), then OpenRouter (`openrouter/free`), then Gemini (`gemini-2.5-flash`). If one fails or hits a rate limit, the next one answers. Voice uses Groq Whisper by default; switch to offline Whisper in Settings if you prefer.

## Hotkeys

| Keys | Action |
|---|---|
| Ctrl+Shift+V | Show or hide the overlay |
| Ctrl+Shift+S | Capture the screen and ask |
| Ctrl+Shift+A | Capture a region |
| Ctrl+Shift+C | Focus chat |
| Ctrl+, | Settings |
| Ctrl+Alt+Q | Panic: wipe and hide |

## What is hidden from screen share

| Setup | Overlay hidden? |
|---|---|
| Windows 10 2004+ or Windows 11, Zoom / Meet / Teams / OBS, full screen or window share | Yes. It uses `WDA_EXCLUDEFROMCAPTURE`. |
| Someone filming the screen, hardware capture, or proctoring software that works at driver level or inspects running processes | No |
| macOS 14 or older | Yes (`sharingType = none`) |
| macOS 15 or newer, apps that capture with ScreenCaptureKit (native Zoom, Teams, QuickTime, OBS) | No. Apple's flag is ignored. Share one window instead of the screen, or keep the overlay on a display you do not share. |

Test it yourself before you rely on it: start a call or recording with a second account or device, share your screen, and check what the other side sees. Using an assistant may be against the rules of an interview, exam or employer. That is your call and your responsibility.

## macOS (best effort)

A `macOS build` workflow produces an unsigned `.dmg` artifact. Microphone and screenshots work. System audio needs a virtual device such as BlackHole. There is no local OCR on macOS, so screenshots go to a vision model. Allow Screen Recording and Microphone in System Settings.

## Build from source

```bash
npm ci
npx tauri build --bundles nsis   # Windows
npx tauri dev
```

Needs Node 22 and Rust stable. On Windows also the MSVC build tools.

## License

Apache-2.0, same as upstream. See `LICENSE`.

## Web backend (no provider keys on your PC)

The Custom / "Web backend" route points at the OpenCluely web app (`web/`, a Cloudflare Worker that holds the Groq, OpenRouter and Gemini keys server-side). In Settings, paste only the web app's access code into that route's key box. The app then streams answers through the Worker with automatic fallback. Provider keys you enter locally are still tried first.
