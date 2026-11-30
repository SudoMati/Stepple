# Stepple

A music maker for people who have never made music. Rows of squares for drums,
a piano grid for melodies, a song view to line your loops up, and one plain
sentence about everything you point at. Underneath sits a real audio engine,
so it grows with you: effects, plugins, sampled instruments, MIDI keyboards
and export to MP3, WAV, FLAC and MIDI.

It also has a built-in MCP server, so an AI assistant such as Claude can
build and change songs while you watch, and Undo takes back anything it did.

> Status: early. Built and run on macOS only so far. Windows and Linux are
> intended but untested.

## What it does

- **Beat grid and piano roll.** Eight patterns of one, two or four bars; hit
  types (loud, soft, rolls), swing and a "human feel" setting; notes locked to
  a key so wrong notes are hard to play; chord mode and "Surprise me".
- **Song view.** 64 bars, one row per sound; fades and filter sweeps over time.
- **Sounds.** 29 built-in drum sounds and a synth with eleven shapes, a sub
  layer, slide, squelch and ready-made sounds.
- **Effects per row.** Crunch, echo, space, pump, tone controls, compressor,
  chorus, phaser, flanger, width, lo-fi, and a tempo-synced wobble.
- **Plugins.** VST3 instruments and effects, with their own windows.
- **Real instruments.** Sampled pianos, choirs, strings and more through the
  free [Decent Sampler](https://www.decentsamples.com/product/decent-sampler-plugin/)
  plugin: put instruments in `~/Stepple Instruments` and pick them by name.
- **Playing live.** The computer keyboard is a piano, MIDI keyboards work when
  plugged in, and Record writes what you play into the pattern.
- **Files.** Autosave, dated backups, recent songs, undo for everything,
  18 genre starter songs, MIDI import.
- **For AI assistants.** An MCP server on `http://127.0.0.1:47821/mcp` with
  tools to read, edit, play, measure and export the song.

## Running it

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22 or newer,
[pnpm](https://pnpm.io) and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```bash
pnpm install
pnpm tauri dev
```

To build an app you can double-click:

```bash
pnpm tauri build
```

## Letting an AI make music

With the app running, add its address to any assistant that speaks MCP. For
Claude Code:

```bash
claude mcp add --transport http stepple http://127.0.0.1:47821/mcp
```

Then ask for something like "make a chill 90 BPM beat with a dreamy melody".
The assistant's `get_guide` tool has recipes for each genre.

## How the code is laid out

| Where | What |
|---|---|
| `src/` | The screen: SvelteKit with Svelte 5, TypeScript |
| `src-tauri/src/project.rs` | The song itself and every edit that can be made to it |
| `src-tauri/src/sequencer.rs` | The audio engine: plays a song into sound, live and for export |
| `src-tauri/src/effects.rs`, `sounds.rs` | Effects and the built-in drum sounds |
| `src-tauri/src/plugins.rs`, `instruments.rs` | VST3 hosting and sampled instruments |
| `src-tauri/src/midi.rs`, `export.rs`, `storage.rs` | MIDI, sound files, song files |
| `src-tauri/src/mcp.rs` | The server AI assistants talk to |
| `src-tauri/src/templates.rs` | The genre starter songs |

Every change to a song, whether from the screen, a MIDI keyboard or an AI,
goes through the same list of commands in `project.rs`, which is what makes
undo, autosave and the MCP server simple.

## Tests

```bash
pnpm check
```

```bash
cd src-tauri && cargo test --lib
```

The engine tests need no sound card. Tests that use a real plugin only run
when Surge XT is installed.

## Roadmap

See [TODO.md](TODO.md) for what exists, what is missing and what was learned
along the way.

## Licence

Not settled yet (`package.json` says MIT for now). Note that the MP3 encoder
(LAME) is LGPL, and that sampled instruments and plugins keep their makers'
own licences and are not part of this repository.
