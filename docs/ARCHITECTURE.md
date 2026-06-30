# ramp architecture

## Dependency tree

```
ramp (~740 lines of Rust)
├── eframe (0.34, glow backend)
│   ├── egui (immediate mode GPU UI)
│   ├── glow (OpenGL, no wgpu)
│   ├── glutin (window creation)
│   └── winit (event loop, x11 + wayland)
├── rodio (0.17, symphonia-mp3)
│   ├── cpal (audio output)
│   └── symphonia (pure Rust MP3 decode)
├── reqwest (0.12, blocking + rustls-tls)
│   └── rustls (pure Rust TLS)
├── serde + serde_json (JSON)
├── dirs (XDG config paths)
└── anyhow (error handling)
```

## Source files

| File | Lines | Role |
|------|-------|------|
| `main.rs` | 22 | eframe::run_native() entry point |
| `api.rs` | 132 | Station struct (serde), Client (reqwest) |
| `theme.rs` | 51 | opencode dark palette, apply_theme() |
| `app.rs` | 537 | RadioApp state machine, audio, UI |

## Audio pipeline

```
User clicks "▶" station
  │
  ├─ Thread A: audio playback
  │   StreamReader (reqwest GET stream)
  │   → rodio::Decoder (symphonia-mp3)
  │   → rodio::Sink → cpal → ALSA → speakers
  │
  └─ Thread B: ICEcast metadata
      Separate reqwest GET with "Icy-MetaData: 1"
      → read icy-metaint header
      → parse StreamTitle='Artist - Song'
      → store in Arc<Mutex<Option<String>>>
      → UI reads on each frame
```

## Theme

Uses the opencode dark palette:

| Token | Hex | Use |
|-------|-----|-----|
| `neutral` | `#0A0A0A` | Window background |
| `ink` | `#EEEEEE` | Text |
| `accent` | `#9D7CD8` | Primary accent, active fills |
| `success` | `#7FD88F` | Play/active indicator |
| `error` | `#E06C75` | Stop button |
| `text-weak` | `#808080` | Muted text, subtitles |

## Data flow

```
UI events (click station, search, etc.)
  → AppAction enum (mpsc channel)
  → process_actions() dispatches
      ├─ Play(url) → spawn audio + metadata threads
      ├─ Stop → set atomic bool, sink.stop()
      └─ Search/Pill → spawn HTTP thread → fetch_stations()
                          → send result via search_tx (mpsc)
                          → read in process_actions() next frame
```

## Missing (intentionally skipped)

- **Favorites persistence** — API ready, UI not wired
- **Genre/country dropdowns** — API supports it, placeholder exists
- **Volume normalization** — rodio Sink.set_volume() available
- **Desktop notifications** — notify-rust crate exists but not added
- **Light theme** — palette data ready, no toggle UI
- **Crossfader** — simple stop/play transition for v1

Add these when the basic play flow is validated.
