# Roadmap and to-dos

`[x]` is built, `[ ]` is not. Items marked **(gap)** are shortcomings found while
building the first versions; the rest is the full wish list for a free app that ships
with a lot of instruments, effects and sounds.

## What exists today

- [x] Desktop app shell (Tauri + Svelte UI, Rust audio engine), run on macOS only so far
- [x] Beat grid, piano roll with scale lock, 8 patterns (A–H), 64-bar song view
- [x] 23 built-in drum sounds, one synth with 11 shapes and 25 ready-made sounds
- [x] Patterns of 1, 2 or 4 bars
- [x] VST3 instrument plugins on synth tracks and effect plugins on any track, with their own windows
- [x] Drum hit types (loud, soft, rolls of 2/3/4) and swing
- [x] Ten genre starter songs (house, techno, trap, boom bap, Brazilian phonk, pop, K-pop, rock, drum & bass, lo-fi)
- [x] Per-track effects: crunch, echo, space (reverb), pump
- [x] WAV export of a pattern or the whole song
- [x] Save / open song files, autosave between sessions, undo / redo
- [x] Built-in MCP server so AI assistants can read, edit, play and export the song
- [x] Plain-language help bar for every control

## Next up: proper bass lines and sound design

Found while writing two techno tracks with the app. These are the things that were
worked around or simply not possible, in rough order of how much they would add.
The plain name comes first, the usual studio word in brackets.

### The bass itself
- [x] Slide between notes (glide / portamento); with Slide on the synth plays one note at a time and overlapping notes are tied
- [x] Loud and soft notes (velocity) for synth notes, with a loudness lane under the piano roll
- [x] A filter that opens and closes on every note (Bite, the filter envelope) and a Squelch knob (resonance), plus Acid bass, Rubber bass and Screamer sounds
- [x] Accents, ghost notes and rolls on drum steps
- [x] Own knob for how fast Bite closes (Bite time)
- [ ] A choice of slide style
- [x] A play-one-note-at-a-time switch without slide (One at a time)
- [x] A deep layer an octave below the note (Sub) and a hiss layer (Air)
- [x] Patterns of 1, 2 or 4 bars, edited one bar at a time; in the song a run of the same letter plays the bars in order
- [ ] Notes cannot be dragged from one bar of a long pattern into the next (they can be made to ring across the bar line)
- [ ] Show a whole long pattern at once (zoom out) instead of one bar per page
- [ ] The genre starters still use four one-bar patterns per chord sequence; rebuild them as single 4-bar patterns
- [x] Tunable sounds: a Tune slider per track pitches a drum up or down, or transposes a synth or plugin track
- [x] More scales: phrygian, dorian, harmonic minor, blues

### Movement
- [x] Wobble (LFO): moves a track's volume, left/right position or brightness back and forth in time with the beat; smooth, ramp or chop
- [ ] Wobble on pitch and on a synth's own knobs (brightness, resonance); free-running speeds; a wobble per sweepable effect
- [x] Sweeps (automation): slide volume, pan, cuts, bass, treble, crunch, echo, space, lo-fi or chorus in a straight line across song bars (fade-ins, filter build-ups); up to 8 per track
- [ ] Draw sweeps as curves on the song view instead of typing bar numbers; sweeps for synth knobs, tempo and the shared echo and reverb; sweeps while a pattern repeats
- [x] Swing
- [x] Human feel: small random differences in loudness (drums and notes) and timing (drums only)
- [ ] Human feel for the timing of synth notes, and per row rather than for the whole song

### Mix tricks that techno depends on
- [x] Pump (sidechain / ducking): a per-track knob that dips the track each time any kick hits
- [x] Pump speed: how fast pumped rows swell back
- [ ] Choose which row triggers the pump (today: any kick)
- [x] Per-track tone control: low cut, high cut, bass and treble
- [x] Echo settings for the song: repeat time (1 to 8 steps) and how long it keeps repeating
- [x] Darker or brighter echo repeats (Echo tone) and triplet echo times
- [x] Reverb setting for the song: room size (which also sets how long it rings)
- [x] A short gap before the reverb starts (Room gap) and a dark-to-bright Room tone
- [ ] Truly different reverb types (plate, shimmer, spring)
- [ ] Effects on the echo and reverb themselves, and on the whole song (master chain)
- [x] Left/right position per track (pan)

### More ways to wreck a sound
- [x] Bitcrusher (Lo-fi) and chorus per track
- [x] Phaser and flanger per row
- [ ] Ring modulator, frequency shifter
- [ ] Stutter / beat repeat, tape stop, reverse, freeze
- [ ] Metallic and bell-like sounds (FM), noise sweeps and risers as instruments

## Gaps found so far

### Editing and arrangement
- [ ] Patterns of 8 bars, and other grids (triplets, 32nds)
- [x] Play the song from any bar, and repeat a stretch of bars (click and shift-click the "Play from" strip)
- [x] Mute a row from the Song view by clicking its name
- [ ] Volume and solo in the Song view
- [ ] **(gap)** Piano roll is mouse-only; add keyboard editing and multi-select, copy/paste, duplicate
- [x] Per-note loudness and drum hit types (loud, soft, rolls)
- [x] Tracks can be renamed, duplicated, moved up and down, and soloed (in the FX row)
- [ ] Drag rows to reorder them, and choose a colour per row
- [ ] **(gap)** Only 8 patterns and 16 tracks; raise or remove the limits
- [ ] Move, copy and stretch blocks in the Song view by dragging (today it is paint-only)
- [ ] Song sections with names (intro, verse, drop) and a "repeat this section" tool
- [ ] Tempo and key changes during the song

### Files and safety
- [x] The app remembers which file a song came from after a restart
- [x] New, Open and opening a backup can be undone
- [x] A dated backup every five minutes of work (the newest 24 are kept), opened from the Recent panel
- [x] Recent songs list
- [x] Eight more genre starters: reggaeton, drill, synthwave, UK garage, afrobeats, trance, dubstep, disco (18 in all), each with a recipe in the AI guide
- [ ] Starters for funk, reggae, jersey club and others
- [ ] Starters are 8 bars of one section; add intro / verse / chorus versions
- [x] The "Add a sound" menu is grouped (kicks, snares and claps, hats and cymbals, percussion, extras)

### Sound engine
- [x] Echo and reverb settings (Echo & Space panel)
- [x] Pan per track
- [x] Volume changes reach drum hits that are already ringing
- [x] Level meters: a line under each row's name and a meter for the whole mix that turns red near the ceiling
- [ ] The master is still only a soft clipper: add a real limiter
- [ ] **(gap)** Audio device, sample rate and buffer size cannot be chosen; no handling of unplugged devices

### AI / MCP

Reviewed after making two songs through the server. The second song took 3 calls and
76 commands; the notes below are what would have made that cheaper or better.

What works well and should stay as it is:
- One `edit_song` tool with a command list. All-or-nothing with "command N failed" made mistakes cheap
- `set_steps` strings (`x...x...`) and `set_song_row` strings (`AAAAB..A`): compact to write and to read back
- `get_song` leaving out empty patterns

Fewer calls and fewer tokens:
- [x] Tracks can be referred to by name, including ones added earlier in the same call, so a song can be built in one call
- [x] `add_track` / `add_synth` take the new track's name, volume, pan, tune, effects and synth sound in one go
- [x] Numbers in `get_song` are rounded to 2 decimals, and the usual note loudness is left out
- [x] `get_song` has a summary form (a ninth of the size on a 12-track song) and can return one track
- [x] `new_song` can start completely empty
- [x] `new_song` takes a genre, and `get_guide` returns genre recipes and sound tips on request
- [x] Repeated notes can be written once with a list of start steps (`starts`)
- [x] Genre recipes and sound tips live in a separate guide the AI asks for
- [ ] The command reference itself is still long (about 1,500 words) and is sent with every tool listing

More control:
- [x] Tracks can be named and renamed
- [x] Play from a bar and repeat a section
- [x] `get_song` says whether it is playing and where
- [x] `edit_song` has a check-only option that changes nothing
- [x] `edit_song` reports notes that fall outside the song's key
- [ ] Offer to snap stray notes into the key
- [ ] Everything in "Next up" above needs matching commands as it is built (velocity, slide, automation, pump, tone, echo and reverb settings)

Better feedback (the AI cannot hear):
- [x] `check_mix` renders the song and reports level, peak, ceiling time, stereo width, low/mid/high balance, each four-bar stretch, each track's level, and warnings in words
- [ ] `check_mix` does not yet notice clashes between tracks (bass against kick) or compare sections by name
- [x] After an edit the reply gives the track list, the number of bars and the length in seconds

Connection:
- [x] If port 47821 is taken the server takes one of the next nine, and the app shows the address it got
- [ ] **(gap)** Any program on the computer can connect; add an optional access token
- [ ] Headless mode (edit song files without the window open)

Deliberately not on the list: more separate tools for things the command list already
covers. Every extra tool costs tokens in every conversation, so new abilities should
be new commands inside `edit_song` unless they return information.

### Project and release
- [x] App name and icon: Stepple
- [ ] **(gap)** Never run on Windows or Linux
- [x] Tauri Rust crate and npm package are on the same minor version (2.12)
- [ ] **(gap)** The real window is not covered by automated tests (engine and MCP are)
- [ ] **(gap)** Decide the licence. GPLv3 unlocks bundling Surge XT, Dexed and similar; closed source rules them out
- [ ] Installers, code signing / notarisation, auto-update, crash reporting
- [x] A CI workflow file for macOS, Windows and Linux (`.github/workflows/ci.yml`)
- [ ] That workflow has never run: the Linux package list is a guess, and Windows has never built
- [ ] Translations, accessibility pass (screen reader, contrast, larger text)
- [x] A real README and a `.gitignore` that keeps songs, exports and downloaded instruments out of the repository
- [ ] At narrow window widths the top bar wraps onto two lines now that it holds the meter, Record and Human
- [ ] None of the controls added in the big batch (meters, Chords, Surprise me, Fade in/out, new effect and Echo & Space sliders) were clicked through in the real window; they were checked in a browser preview with a stand-in engine

## Instruments

### Drums and percussion
- [x] 23 synthesised sounds (kicks, snares, clap, snap, rim, clave, hats, shaker, tambourine, ride, crash, impact, tom, conga, bongo, cowbell, bass, bleep, zap)
- [x] Low and high tom, timbale, triangle, riser and sub drop (29 drum sounds in all)
- [ ] Vinyl crackle, more cymbals and hand percussion
- [x] Pitch per drum sound (the Tune slider)
- [ ] Length, tone and punch knobs per drum sound
- [ ] Whole kits you can swap in one click: 808, 909, acoustic, lo-fi, trap, techno, drum & bass
- [x] A closed hi-hat cuts off an open one that is still ringing
- [ ] Flams, and cut-off groups you can set yourself
- [ ] Sample-based kits (see Samples)

### Synths
- [x] Basic synth: 4 wave shapes, brightness, fade in/out, thickness, pluck, octave
- [x] 10 shapes: buzzy, hollow, thin, soft, pure, organ, electric piano, bell, pitched cowbell, hiss
- [x] 21 ready-made sounds, including 808 bass, acid bass, electric piano, bells, organ and phonk cowbell
- [x] Ready-made sounds also set Crunch (808 bass, power chords and others need it)
- [x] A modelled plucked string for guitar, bass guitar and harp sounds
- [ ] Ready-made sounds do not touch Echo, Space or Pump; let a sound suggest those too
- [ ] The plucked string cannot slide or be thickened, and has no strumming or bends
- [ ] Deeper controls behind an "Advanced" switch: filter envelope and resonance, wobble (LFO), glide, noise, second oscillator, stereo spread
- [ ] Many more ready-made sounds, grouped (bass, lead, pad, keys, pluck, FX), with user-saved presets
- [ ] Acid bass line synth (303-style)
- [ ] Supersaw / trance and big-pad machine
- [ ] FM synth for bells, electric pianos and metallic sounds (Dexed is GPL)
- [ ] Wavetable synth for modern, moving sounds (Surge XT and Vital's engine are GPL)
- [ ] Plucked string, organ, electric piano (physical modelling)
- [ ] Chiptune synth with arpeggios
- [ ] Macro-oscillator with many sound models (Mutable Instruments Plaits, MIT)
- [ ] Vocoder / talkbox, simple formant "vowel" synth

### Sampled instruments
- [x] Real (sampled) instruments through the free Decent Sampler plugin: pick one under "Played by", or `set_instrument` for AI. Instruments are found in `~/Stepple Instruments` (and the project's `instruments` folder while developing)
- [x] `.dslibrary` files in the instrument folders are unpacked automatically
- [ ] A "get more instruments" guide or browser inside the app
- [ ] Instruments in Decent Sampler's own library folder stay silent when loaded this way (cause unknown), so that folder is skipped
- [ ] Waking Decent Sampler (building its window unseen after loading) is macOS-only; on Windows and Linux its window must be opened by hand once
- [x] The piano view greys out the notes a sampled instrument cannot play; AI assistants see each instrument's lowest and highest note
- [x] Choosing another instrument on a row that already uses the sampler takes effect at once, and undo restores a plugin's earlier settings
- [ ] A sampled instrument's own knobs (the choir's Oh/Ah, the cello's fade-in) are not applied in exports, so live and exported sound can differ; today the fix is a separate instrument file per setting (Dave Choir Oh/Ah, the tight Cello versions were made by hand)
- [x] Fade in and Fade out for sampled instruments, in the piano view and for AI (`fade_in`, `fade_out`), applied the same live and in exports
- [ ] The same for an instrument's built-in echo and reverb, and its other knobs (the choir's Oh/Ah)
- [ ] Sampled instruments differ a lot in loudness and are well below the built-in sounds; line them up automatically
- [ ] An export waits a fixed two and a half seconds when a song uses the sampler; very large instruments may need longer, and there is no check that loading finished
- [ ] A real drum kit and a guitar as sampled instruments (none installed yet); let drum rows use a sampled kit
- [ ] Our own sampler engine for SFZ and SoundFont (SF2) libraries, so no outside plugin is needed
- [ ] Bundled free instruments: piano, electric piano, strings, brass, woodwinds, choir, guitar, bass, mallets, orchestral percussion
- [ ] Licence check and credits page for every bundled library

### Playing helpers
- [x] Chord mode: one click places a three-note chord that fits the key
- [ ] Arpeggiator, note repeat, strum
- [x] "Surprise me": a melody in key for the piano view, and a fitting rhythm for a drum row

## Effects

- [x] Crunch (distortion), Echo (tempo-synced ping-pong), Space (reverb), each one knob per track
- [ ] Effect settings: echo time and feedback, reverb type (room, hall, plate, shimmer) and size

### Tone
- [x] Bass and treble, low cut and high cut per track
- [x] A middle band (Middle)
- [ ] A picture of what the tone controls do
- [x] Brightness wobble (the high cut opening and closing in time)
- [ ] A filter that rings (resonance) for the wobble, and auto-wah that follows how loud you play

### Loudness
- [x] Compressor per track (Squash)
- [ ] Limiter on the master, noise gate, transient shaper
- [x] Pump / ducking: a track dips whenever a kick hits

### Dirt
- [x] Bitcrusher (Lo-fi)
- [ ] Tape saturation, more overdrive flavours, vinyl (crackle, wobble, dull)

### Movement
- [x] Chorus; tremolo and auto-pan (as Wobble on volume and on left/right)
- [x] Flanger and phaser
- [ ] Vibrato

### Creative
- [x] Stereo widener (Width)
- [ ] Stutter / beat repeat, tape stop, reverse, pitch shift, harmoniser, freeze

### Mixing
- [ ] Mixer view: volume, pan, solo, meters, effect order per track
- [x] Automation of the main track settings (see Sweeps under Movement)
- [ ] Port the Airwindows collection (hundreds of effects, MIT) behind friendly names

## Samples

- [ ] Use your own sound files (WAV, MP3, FLAC, OGG) as drum sounds; drag and drop from the desktop
- [ ] Sample browser with instant preview, search, favourites
- [ ] Bundled royalty-free (CC0) sample library, so users own what they make
- [ ] Edit a sample: trim, fade, reverse, pitch, loudness
- [ ] Loops that follow the song's tempo and key (time-stretch; signalsmith-stretch is MIT)
- [ ] Chop a loop into slices and play them from the grid
- [ ] Audio clips directly on the song timeline (vocals, recordings)
- [ ] Record from a microphone or the computer's sound
- [ ] Bounce a track or pattern to a new sample

## Plugins (VST and friends)

- [x] Find installed VST3 plugins and tell instruments from effects
- [x] An instrument plugin can play a synth track ("Played by" in the piano roll), with exact note timing, in stereo, through the track's volume and FX
- [x] Open the plugin's own window; what is set there is saved inside the song
- [x] Plugin tracks are included in WAV export
- [x] A song whose plugin is not installed still opens and plays; that track is silent and a message says why
- [x] AI tools: list plugins, put one on a track, open its window
- [x] An effect plugin per track ("Plugin" in the FX row), on drum and synth tracks, with its own window, saved with the song and included in export

Still to do:
- [ ] More than one effect plugin per track, in an order you choose
- [ ] Effect plugins on the whole song (master), and on the shared Echo and Space
- [x] An amount knob for a plugin effect
- [x] An export keeps going (up to 12 more seconds) while echoes and reverbs are still ringing
- [ ] Plugin windows on Windows and Linux are untested (the hosting library marks them unverified); VST3 was only run on macOS with Surge XT
- [ ] Run each plugin in its own process, so a crash cannot take the app down (the library supports it; not switched on)
- [x] Plugins are only ever loaded and released on the main thread, including for export and scanning (loading elsewhere crashed the app)
- [ ] The app freezes for a few seconds while an export loads its copies of the plugins, and while plugins are scanned the first time; do both in a helper process
- [x] Newly installed or removed plugins are noticed without restarting
- [ ] Exports with plugins are slow in development builds (12 s for a 60 s song with nine plugins); measure a release build
- [ ] Plugin instruments come in very quiet next to the built-in sounds; line their level up automatically
- [ ] Changes made in a plugin's window are not part of undo, and are only stored when its window closes, on save, on export and on quit (not by the 2-second autosave)
- [x] AI can search, read and change any plugin's own settings, including choosing from named options (Surge XT alone has 2855 settings)
- [ ] "Simple knobs": show a plugin's main settings as plain-language controls in the app itself
- [ ] Switching a plugin's type from outside can leave its other settings on leftover values; offer a "reset to this type's defaults"
- [ ] An AI still cannot pick from a plugin's own library of ready-made sounds (Surge's patch browser), only build a sound from its settings
- [ ] Choose from a plugin's own presets without opening its window
- [x] Plugins are told the song's tempo
- [ ] Tell plugins the song position and whether it is playing (not verified that Surge's synced effects follow)
- [ ] Compensate for plugins that add delay (latency)
- [ ] While the app is busy with a plugin (opening its window, saving), that track can drop out for a moment
- [ ] Host CLAP plugins, AU on macOS, LV2 on Linux
- [ ] Our own instruments and effects as CLAP / VST3 plugins for other apps (later)

## MIDI

- [x] Play and record from a MIDI keyboard or pad controller (plug in at any time; notes snap to the nearest step; recording works while a pattern repeats)
- [x] A metronome tick on each beat while Record is on
- [ ] Recording while the song plays, recording without snapping to steps, a count-in, sustain pedal and pitch bend
- [ ] Choose which keyboard plays which track (today every keyboard plays the selected row)
- [ ] MIDI keyboards were tested with a pretend device only, on macOS; try real hardware, Windows and Linux
- [x] Computer keyboard as a piano (A S D F… and W E T Y U, Z/X for octaves) and number keys as drum pads
- [ ] Map hardware knobs to app controls ("MIDI learn")
- [x] Export the song or a pattern as a standard MIDI file; open a MIDI file as a new song (cut into four-bar patterns, up to 64 bars and 16 tracks)
- [ ] MIDI import ignores tempo changes, time signatures other than 4/4, swing and anything finer than a sixteenth note; drag a MIDI file onto one track
- [ ] Send MIDI out to hardware synths; sync tempo with other gear and apps

## Export and sharing

- [x] MP3 (192 kbps) and FLAC export
- [ ] OGG export, and a choice of MP3 quality
- [x] Stems: one file per track, into a folder
- [x] Loudness matching on export (-14 LUFS, peaks kept 1 dB under the maximum)
- [ ] Share a song file with its samples bundled inside

## Learning and ease of use

- [ ] Before/after sound demos in the help bar for every effect and knob
- [x] Guided tour on first start (and from Help), eight stops
- [ ] A tour that waits for you to do each thing, and short lessons per genre
- [x] Genre starter songs in the New menu
- [x] Glossary of about 40 music words in plain language, with search (Help)
- [x] Light theme
- [x] The look follows the computer's light/dark setting (Auto), or can be fixed to Light or Dark
- [ ] Colour choices; check the light theme's contrast everywhere (piano roll and song view were only looked at briefly)
