# ramp

A zero-bloat internet radio player built in pure Rust.

**7 crate dependencies, one system package (`libasound2-dev`), ~800 lines.**

Discover and play 50,000+ internet radio stations from [radio-browser.info](https://www.radio-browser.info/).

## Quick start

```bash
# Debian/Ubuntu — only system dep for audio
sudo apt install libasound2-dev

# Build and run
cargo run --release
```

## Stack

| Area | Crate | Why |
|------|-------|-----|
| GUI | `eframe` + `egui` | Immediate mode, GPU-accelerated, no system deps |
| Audio | `rodio` + `symphonia-mp3` | Streaming MP3 decode, no GStreamer |
| HTTP | `reqwest` + `rustls-tls` | Blocking client for API + stream, pure Rust TLS |
| Config | `dirs` + `serde_json` | XDG config paths, JSON state persistence |

Zero GTK, zero GStreamer, zero OpenSSL, zero Flatpak.

## Layout

```
┌──────────────────────────────────────────────────┐
│ ⏹ Radio Paradise — Sade - Smooth Operator       │
│ [▶] Volume: [══════════════O═══════════════]     │
├──────────────────────────────────────────────────┤
│ [🎲 Discover] [🔥 Trending] [⭐ Popular]          │
│ Search: [___________________________] [Search]   │
├──────────────────────────────────────────────────┤
│ ▶ Station A  128k · Ambient · United States      │
│ ▶ Station B  96k · Electronic · Germany          │
│ ▶ Station C  192k · Jazz · France                │
└──────────────────────────────────────────────────┘
```

## License

GPL-3.0-or-later

## Credits

Stacks egui + rodio + symphonia + reqwest + rustls — pure Rust from GPU to audio.
