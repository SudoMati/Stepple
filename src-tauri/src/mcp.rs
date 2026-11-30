//! A Model Context Protocol server, so AI assistants can read and write the
//! song that is open in the app.
//!
//! It speaks MCP's Streamable HTTP transport in its simplest form: every
//! JSON-RPC request is a POST to `/mcp` and gets a plain JSON response.
//! Edits go through the same [`Command`]s as the UI, so everything an AI does
//! shows up live and can be undone.
//!
//! The server only listens on this computer (127.0.0.1) and checks the `Host`
//! and `Origin` headers, so web pages open in a browser cannot reach it.

use crate::export::{self, What};
use crate::project::{step, Command, Project, Scale, Source, DEFAULT_VELOCITY, PATTERNS, SONG_BARS};
use crate::sequencer::Mode;
use crate::{storage, templates, AppState};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};

pub const PORT: u16 = 47821;
/// The port the server actually got.
static IN_USE: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(PORT);
const SUPPORTED_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const MAX_BODY_BYTES: u64 = 1024 * 1024;
const PATTERN_LETTERS: [&str; PATTERNS] = ["A", "B", "C", "D", "E", "F", "G", "H"];
const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

const INSTRUCTIONS: &str = "\
This server controls a beginner-friendly music app that is open on the user's screen. \
Every change you make appears there live and the user can undo it.

How a song is built:
- Tracks are instruments. A drum track plays one sound; a synth track plays notes.
- There are 8 patterns, numbered 0 to 7 and shown to the user as A to H. A pattern is ONE bar \
of 16 steps (sixteenth notes), and holds content for every track.
- The song grid says, per track and per bar, which pattern plays (or silence). The song is up \
to 64 bars and ends after the last block.

Typical workflow: call get_song, then edit_song to add tracks, then edit_song again to fill \
patterns (set_steps, set_notes) and arrange them (set_song_row), then play to let the user hear it. \
Build songs in layers: start sparse, add tracks over time, use a second pattern for variation.

Pitches are MIDI note numbers from 36 (C2) to 84 (C6); 60 is middle C. Keep melodies inside the \
song's key and scale unless the user asks otherwise.";

/// Something the UI needs to hear about after a tool call.
pub enum Notice {
    /// The song changed.
    Project(Project),
    /// Playback started or stopped.
    Playing(bool),
}

// ---------------------------------------------------------------------------
// HTTP transport
// ---------------------------------------------------------------------------

/// Starts the server on its own thread and returns the address to connect to.
pub fn start(handle: AppHandle) -> Result<String, String> {
    // The usual port, or one of the next few when another program (or a second copy of the app) has it.
    let (server, port) = (PORT..PORT + 10)
        .find_map(|port| tiny_http::Server::http(("127.0.0.1", port)).ok().map(|server| (server, port)))
        .ok_or_else(|| format!("Ports {PORT} to {} are all taken", PORT + 9))?;
    IN_USE.store(port, std::sync::atomic::Ordering::Relaxed);
    std::thread::Builder::new()
        .name("mcp-server".into())
        .spawn(move || {
            for request in server.incoming_requests() {
                serve(request, &handle);
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(format!("http://127.0.0.1:{port}/mcp"))
}

fn header<'a>(request: &'a tiny_http::Request, name: &'static str) -> Option<&'a str> {
    request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

/// Only requests addressed to this computer by its local name are allowed.
/// This stops "DNS rebinding", where a website points its own name at 127.0.0.1.
fn host_allowed(host: Option<&str>) -> bool {
    let port = IN_USE.load(std::sync::atomic::Ordering::Relaxed);
    matches!(host, Some(h) if h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"))
}

/// Browsers attach an `Origin` to requests made by web pages. Only pages
/// served from this computer may talk to the server; other programs send none.
fn origin_allowed(origin: Option<&str>) -> bool {
    let Some(origin) = origin else { return true };
    let Some(rest) = origin.strip_prefix("http://") else { return false };
    let host = rest.split(':').next().unwrap_or("");
    host == "127.0.0.1" || host == "localhost"
}

fn respond(request: tiny_http::Request, status: u16, body: Option<&Value>) {
    let text = body.map(Value::to_string).unwrap_or_default();
    let mut response = tiny_http::Response::from_string(text).with_status_code(status);
    if body.is_some() {
        let json = tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap();
        response = response.with_header(json);
    }
    if status == 405 {
        response = response.with_header(tiny_http::Header::from_bytes(&b"Allow"[..], &b"POST"[..]).unwrap());
    }
    let _ = request.respond(response);
}

fn serve(mut request: tiny_http::Request, handle: &AppHandle) {
    if !host_allowed(header(&request, "Host")) || !origin_allowed(header(&request, "Origin")) {
        return respond(request, 403, None);
    }
    if request.url().split('?').next() != Some("/mcp") {
        return respond(request, 404, None);
    }
    if *request.method() != tiny_http::Method::Post {
        return respond(request, 405, None);
    }

    let mut body = String::new();
    let read = request.as_reader().take(MAX_BODY_BYTES + 1).read_to_string(&mut body);
    if read.is_err() || body.len() as u64 > MAX_BODY_BYTES {
        return respond(request, 413, None);
    }
    let Ok(message) = serde_json::from_str::<Value>(&body) else {
        return respond(request, 400, Some(&rpc_error(Value::Null, -32700, "The request is not valid JSON")));
    };

    // Tell the window about changes, so the user sees them as they happen.
    let notify = |notice| {
        let _ = match notice {
            Notice::Project(project) => handle.emit("project-changed", project),
            Notice::Playing(playing) => handle.emit("mcp-playing", playing),
        };
    };
    let app = handle.state::<AppState>();
    match handle_message(&app, &notify, &message) {
        Some(reply) => respond(request, 200, Some(&reply)),
        None => respond(request, 202, None), // a notification: nothing to answer
    }
}

// ---------------------------------------------------------------------------
// JSON-RPC and MCP methods
// ---------------------------------------------------------------------------

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Handles one JSON-RPC message. Returns `None` for notifications.
pub fn handle_message(app: &AppState, notify: &dyn Fn(Notice), message: &Value) -> Option<Value> {
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        // Not a request: either a response to something we never asked, or junk.
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        return message.is_array().then(|| rpc_error(id, -32600, "Send one message at a time"));
    };
    let id = message.get("id").cloned()?; // no id means it is a notification
    let params = message.get("params").cloned().unwrap_or(Value::Null);

    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = SUPPORTED_VERSIONS.iter().find(|v| **v == asked).unwrap_or(&SUPPORTED_VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "stepple", "title": "Stepple", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tool_list() }),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if !tool_list().iter().any(|t| t["name"] == name) {
                return Some(rpc_error(id, -32602, &format!("Unknown tool: {name}")));
            }
            // Tool failures are reported inside the result, so the model can read them and retry.
            let (text, failed) = match call_tool(app, notify, name, &args) {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        _ => return Some(rpc_error(id, -32601, &format!("Unknown method: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

// ---------------------------------------------------------------------------
// Tools
// ---------------------------------------------------------------------------

fn tool_list() -> Vec<Value> {
    let none = json!({ "type": "object", "properties": {} });
    let pattern = json!({ "type": "integer", "minimum": 0, "maximum": 7, "description": "Pattern number: 0 is A, 7 is H." });
    let what = json!({ "type": "string", "enum": ["song", "pattern"], "description": "The whole song, or one pattern on repeat." });
    vec![
        json!({
            "name": "get_song",
            "description": "Read the song that is open in the app: tempo, key, tracks with their ids and settings, every non-empty pattern, the song arrangement, and whether it is playing. Call this first. To save words on later calls, pass detail: \"summary\" (no steps or notes) or `track` (one track only, by id or name).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "detail": { "type": "string", "enum": ["full", "summary"] },
                    "track": { "description": "A track id or name, to read just that track." },
                },
            },
        }),
        json!({
            "name": "check_mix",
            "description": "Render the song (or one pattern) and measure it, since you cannot listen: length, average and peak level, how much it presses against the ceiling, stereo width, the low / middle / high balance, the level of each four-bar stretch, each track's own level, and plain-language warnings (a silent or buried track, a crushed or dull mix). Use it after arranging or mixing, then fix what it points out.",
            "inputSchema": { "type": "object", "properties": { "what": what, "pattern": pattern } },
        }),
        json!({
            "name": "edit_song",
            "description": EDIT_HELP,
            "inputSchema": {
                "type": "object",
                "required": ["commands"],
                "properties": {
                    "commands": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 200,
                        "items": {
                            "type": "object",
                            "required": ["type"],
                            "properties": { "type": { "type": "string", "enum": COMMAND_TYPES } },
                        },
                    },
                },
            },
        }),
        json!({
            "name": "undo",
            "description": "Take back the last change to the song (one edit_song call is one step). The user has the same Undo button.",
            "inputSchema": none,
        }),
        json!({
            "name": "redo",
            "description": "Bring back the change that was just undone.",
            "inputSchema": none,
        }),
        json!({
            "name": "play",
            "description": "Start playing through the user's speakers. `what` is \"song\" for the arrangement or \"pattern\" to repeat one pattern. The song starts at `from_bar` (0 is the first bar) and, with `until_bar`, keeps repeating the bars from there up to but not including it, which is how to audition one section.",
            "inputSchema": {
                "type": "object",
                "required": ["what"],
                "properties": {
                    "what": what,
                    "pattern": pattern,
                    "from_bar": { "type": "integer", "minimum": 0 },
                    "until_bar": { "type": "integer", "minimum": 1 },
                },
            },
        }),
        json!({
            "name": "stop",
            "description": "Stop playback.",
            "inputSchema": none,
        }),
        json!({
            "name": "export_wav",
            "description": "Render audio to a sound file (44.1 kHz stereo). `path` must be absolute and end in .wav, .mp3 (192 kbps) or .flac; a path ending in .mid writes the notes as a standard MIDI file instead (no sound; for other music programs). For a pattern, `loops` is how many times it repeats (1-64, default 4). normalise: true makes the file as loud as other music (-14 LUFS, peaks kept 1 dB under the maximum); use it for anything the user will share. separate_tracks: true writes one file per track into the folder `path` instead (for mixing elsewhere), in `format` wav, mp3 or flac.",
            "inputSchema": {
                "type": "object",
                "required": ["path", "what"],
                "properties": {
                    "path": { "type": "string" },
                    "what": what,
                    "pattern": pattern,
                    "loops": { "type": "integer", "minimum": 1, "maximum": 64 },
                    "normalise": { "type": "boolean" },
                    "separate_tracks": { "type": "boolean" },
                    "format": { "type": "string", "enum": ["wav", "mp3", "flac"] },
                },
            },
        }),
        json!({
            "name": "save_song",
            "description": "Save the song to a file that the app can open again. `path` must be absolute and end in .stepple.",
            "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": { "type": "string" } } },
        }),
        json!({
            "name": "open_song",
            "description": "Replace the open song with one from a .stepple file (or an older .song file), or build one from a standard MIDI file (.mid: cut into 4-bar patterns, up to 64 bars and 16 tracks, built-in sounds; `remarks` lists what did not fit). The user can undo this. `path` must be absolute.",
            "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": { "type": "string" } } },
        }),
        json!({
            "name": "new_song",
            "description": "Replace the open song with a new one. The user can undo this; ask before discarding work the user cares about. Without `genre` you get an empty song with kick, snare, hi-hat, clap and synth tracks. With `genre` (house, techno, trap, hiphop, phonk, pop, kpop, rock, dnb, lofi, reggaeton, drill, synthwave, garage, afrobeats, trance, dubstep, disco) you get a finished 8-bar starter in that style (four one-bar patterns A-D played twice) that you can then reshape; it is usually the fastest way to begin, and reading it back with get_song shows how the genre is built.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "genre": { "type": "string", "enum": templates::TEMPLATES.iter().map(|t| t.id).collect::<Vec<_>>() },
                    "empty": { "type": "boolean", "description": "Start with no tracks at all." },
                },
            },
        }),
        json!({
            "name": "list_plugins",
            "description": "List the instrument and effect plugins (VST3) installed on the user's computer. An instrument can play a synth track in place of the built-in synth. Takes a moment, because each plugin is asked what it is.",
            "inputSchema": none,
        }),
        json!({
            "name": "show_plugin_window",
            "description": "Open a plugin's own window on the user's screen, so the user can pick and shape its sound. By default this is the instrument plugin that plays the track; pass effect: true for the track's effect plugin. You cannot see or operate that window yourself.",
            "inputSchema": { "type": "object", "required": ["track"], "properties": { "track": { "type": "integer" }, "effect": { "type": "boolean" } } },
        }),
        json!({
            "name": "get_plugin_settings",
            "description": "Read the own settings (parameters) of a plugin that is on a track: the instrument plugin that plays it, or with effect: true its effect plugin. Plugins can have thousands of settings, so search by words from the name (for example \"filter cutoff\" or \"delay time\") rather than listing everything; results come a page at a time. Each setting has an id, a name, a value from 0 (lowest) to 1 (highest), and `shown`: the value the way the plugin displays it. Settings that are a choice between named things list their `options` when 15 or fewer settings are returned.",
            "inputSchema": {
                "type": "object",
                "required": ["track"],
                "properties": {
                    "track": { "type": "integer" },
                    "effect": { "type": "boolean" },
                    "search": { "type": "string", "description": "Words that must all appear in the setting's name. Leave out to list everything." },
                    "offset": { "type": "integer", "minimum": 0 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Settings per page, 30 if left out." },
                },
            },
        }),
        json!({
            "name": "set_plugin_settings",
            "description": "Change settings of a plugin that is on a track (see get_plugin_settings for their names and ids). Each change names one setting by `id` or by exact `name`, and gives either `value` (0 to 1) or, for a choice between named things, `option` (the name, for example \"Reverb 1\"). All changes are checked first and none is made if any is wrong. The result shows each setting as the plugin now displays it; read that to check you landed where you meant to, since 0 to 1 does not map evenly onto what is shown. Changing a plugin's type or mode can rename its other settings and leave them on leftover values that make no sense for the new type (a cut-off at 14 Hz, say), so list them again afterwards and set the ones that matter. These changes are saved with the song but are not part of undo.",
            "inputSchema": {
                "type": "object",
                "required": ["track", "settings"],
                "properties": {
                    "track": { "type": "integer" },
                    "effect": { "type": "boolean" },
                    "settings": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 200,
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "integer" },
                                "name": { "type": "string" },
                                "value": { "type": "number", "minimum": 0, "maximum": 1 },
                                "option": { "type": "string" },
                            },
                        },
                    },
                },
            },
        }),
        json!({
            "name": "get_guide",
            "description": "Recipes for making music in this app: how each genre is built (tempo, drum patterns, sounds, effects) and sound-design tips. Read it once before writing in a style you have not used here yet.",
            "inputSchema": none,
        }),
    ]
}

const COMMAND_TYPES: &[&str] = &[
    "set_bpm", "set_swing", "set_humanize", "set_scale", "set_mix", "add_track", "add_synth", "remove_track", "rename_track", "duplicate_track",
    "move_track", "set_volume", "set_muted", "set_solo", "set_pan", "set_tune",
    "set_fx", "set_effect_amount", "set_wobble", "set_sweeps", "set_synth", "set_plugin", "set_effect", "set_steps", "set_step", "set_notes", "add_note", "set_velocity", "set_pattern_bars", "clear_pattern", "copy_pattern",
    "set_song_row", "set_bar", "clear_song",
];

const GUIDE: &str = r#"GENRE RECIPES (patterns are one bar of 16 steps; x hit, X loud, o soft, 2/3/4 rolls)
Each has a ready-made starter: new_song {"genre": id}. Typical layout: 4 patterns A-D (one chord each), song rows like "ABCDABCD", bring tracks in a few bars apart.

house (120-128 BPM, minor): kick x...x...x...x... ; open hat ..x...x...x...x. ; clap ....x.......x... ; soft/normal closed hats; off-beat saw bass with pump 0.6; epiano or organ chord stabs with pump and reverb.
techno (128-140, phrygian or minor): hard_kick on every beat with drive; "bass" drum between kicks with drive + reverb + pump as a rumble; 16th hats with accents; rim with echo; acid bass (saw, brightness 0.25, resonance 0.8, bite 0.7, glide 0.35, octave -1; accents and overlapping notes for slides); a dark drone with heavy reverb and pump. Few chords, lots of texture.
trap (130-150, minor): kick x.....x...x..... ; trap_snare only on step 8 (half-time) ; hats x.x.x.x.x.3.x.x. with rolls ; 808 = sine, octave -1, glide 0.4, pluck 0.35, drive 0.5, long notes that follow the kick; sparse bell or pluck melody with echo.
hiphop / boom bap (85-95, minor, swing 0.5-0.6): kick x.....x...x..... ; snare ....x.......x... with soft ghost notes; hats x.o.x.o.x.o.x.o. ; sine sub bass; epiano 7th chords, a little drive for dust.
phonk, Brazilian (125-135, phrygian): hard_kick x..x..x.x..x..x. with drive 0.8; clap on 4 and 12; loud/normal 16th hats with rolls at bar ends; 808 with drive 0.85; the melody is a synth with wave cowbell (pluck 0.7, drive 0.5), a short repetitive riff around the root.
pop (95-125, major): kick x.....x.x....... ; snare ....x.......x... ; 8th hats; tambourine or clap layer; four chords (for example C G Am F) on epiano; triangle bass on the roots; a simple square or bell tune with echo.
kpop (100-130, minor): syncopated kick x..x..x...x..x.. ; clap + snap together; hats with rolls; an impact at phrase starts; thick saw chords (thickness 1) with pump; sliding sine bass; a bell hook an octave up.
rock (110-160, minor): kick x.....x.x.....x. ; loud snare ....X.......X... ; 8th hats X.x.X.x. ; crash at phrase starts; tom fills; "guitar" = wave string, brightness 0.7, pluck 0.3, drive 0.8, power chords (root, fifth, octave) in steady 8ths; square bass on the roots; pulse lead with drive and glide.
dnb (165-178, minor): kick x.........x..... ; loud snare on 4 and 12 with soft ghosts ....X..o.o..X... ; 8th hats, shaker, ride; "reese" bass = saw, thickness 1, brightness 0.3, octave -1, glide, long notes; slow pads with reverb.
lofi (70-90, major or dorian, swing 0.6): soft kick, rim instead of snare, x.o.x.o. hats; epiano maj7/min7 chords with low brightness, drive 0.2 and reverb 0.4; sine bass; sparse bell notes with echo.

reggaeton (90-100, minor): the dembow: kick x...x...x...x... with snare ...x..x....x..x. ; hats in 8ths, shaker, conga; a sine bass with sub that hits with the kick and jumps a fifth; a short pluck melody with echo.
drill (138-144, minor): kick x......x..x..... ; trap_snare on steps 8 and 14 ; hats x.xx.x3.x.xx.x2. ; an 808 (sine, octave -1, glide 0.5) sliding between long notes; cold, sparse keys with reverb.
synthwave (80-110, minor): kick on every beat, snare on 4 and 12 with reverb 0.6; saw bass in 16ths jumping octaves; thick saw pad (thickness 0.8); square lead with echo; low tom fills.
garage (128-134, minor, swing 0.3-0.4): two-step: kick x.........x..... ; snare ....x.......x... ; shuffled hats ..x.o.x...x.o.xo ; organ bass that jumps an octave; chopped epiano chords off the beat.
afrobeats (100-115, major, swing 0.2): kick x.....x...x..... ; rim ...x..x....x..x. ; shaker in 16ths; congas; snap on 4 and 12; a bouncing sine bass; bell melody and soft key stabs.
trance (136-140, minor): kick on every beat, open hat between, clap on 4 and 12; off-beat saw bass with pump 0.6; saw chords with thickness 1 and pump 0.75; a 16th-note pluck arpeggio with echo.
dubstep (140, minor): half-time: kick x.........x..... ; snare on step 8 with reverb; lots of space; a sine sub; a thick resonant saw bass with set_wobble on the filter (steps 2 or 3, depth 1) and drive 0.6; sub_drop on the first step of a section.
disco (112-124, dorian or minor): kick on every beat, open hat between, clap on 4 and 12, cowbell and tambourine; a square bass jumping octaves in 8ths; epiano chord stabs off the beat; a high saw string line.
Other styles from the same parts: funk (100-115, swing 0.3, 16th-note hats, slap-like square bass with bite, chord stabs); reggae (70-90, rim and kick together on step 8, organ stabs on the off-beats); jersey club (130-140, kick x..x..x...x.x...).

SOUND TIPS
- Kick and bass fight: give the bass pump 0.4-0.7, or keep its notes off the kick steps.
- Reverb and echo belong on claps, snares, stabs and leads; keep them off kicks and basses.
- Accents (X, velocity 1) and ghost notes (o, velocity 0.4-0.6) make a pattern groove.
- Build a song by adding and removing tracks between bars rather than changing notes.
- A fill in the last bar of every four (extra kick or snare hits, a hat roll) signals a change."#;

const EDIT_HELP: &str = r#"Change the song with a list of commands, applied in order. The whole call is all-or-nothing and counts as ONE undo step. Returns the track list with ids, and the song's length. Pass check_only: true beside `commands` to have everything checked without changing the song.

Each command is an object with a "type". `track` is a track id or a track NAME (any case), and a name works for a track added earlier in the same call, so a whole song can be built in one call: give each new track a unique name and refer to it by that. `pattern` is 0-7 (0 = A).

Song settings
- {"type":"set_bpm","bpm":120}  tempo, 40-240
- {"type":"set_humanize","amount":0.3}  human feel, 0-1: every hit and note lands a little differently in loudness, and drum hits a few thousandths of a second late at random. 0 is machine-exact (right for techno); 0.2-0.4 loosens hip-hop, lo-fi, funk and anything with acoustic instruments
- {"type":"set_swing","swing":0.5}  shuffle, 0-1: every second 16th step is played late (0 straight, 1 full triplet feel). Around 0.5-0.6 for hip-hop and lo-fi, 0.2-0.3 for a little groove in house
- {"type":"set_mix","mix":{"echo_steps":3,"echo_feedback":0.55,"reverb_size":0.55}}  the shared echo and reverb that every track's echo and reverb amounts feed: echo_steps = gap between repeats in 16th steps, 1-8 (2 = eighth note, 3 = dotted eighth, 4 = quarter); echo_feedback 0-0.9 = how long the repeats keep going; reverb_size 0 (small room) to 1 (cathedral). Optional, each at its usual value when left out: echo_tone 0-1 (0.5; lower = each repeat duller, dub style; higher = crisp), echo_triplet true/false (repeats a third sooner for a triplet bounce), reverb_tone 0-1 (0.5; low = dark hall, high = bright plate), reverb_gap 0-1 (0; a short wait before the reverb starts, which keeps vocals and snares clear in front of their tail), pump_speed 0-1 (0.5; how fast pumped tracks swell back after a kick: low = slow, heavy breathing; high = tight)
- {"type":"set_scale","root":9,"scale":"minor"}  root 0-11 (0=C, 9=A); scale: major, minor, phrygian (dark, good for techno), dorian, harmonic_minor, blues, pentatonic, minor_pentatonic, chromatic

Tracks
- {"type":"add_track","sound":"kick"}  drum track; sound: kick, deep_kick (long 808-style boom), hard_kick (distorted), snare, trap_snare (short, bright), clap, snap, rim, clave, hat_closed, hat_open, shaker, tambourine, ride, crash, impact (big boom for section starts), tom, conga, bongo, cowbell, bass (low pluck on A), bleep, zap, tom_low, tom_high, timbale, triangle, sub_drop (a deep tone that falls for almost 2 s: put one on the first step of a drop), riser (2 s of swelling hiss that stops dead: start it 8 steps before a change)
- {"type":"add_synth"}  synth track that plays notes
  Both add commands may also carry the new track's set-up, saving a command for each: "name", "volume", "pan", "tune", "fx" and (add_synth only) "synth", with the same values as the commands below. Example: {"type":"add_synth","name":"Bass","volume":0.9,"fx":{"pump":0.5},"synth":{"wave":"saw","brightness":0.3,"attack":0,"release":0.1,"octave":-1}}
- {"type":"remove_track","track":3}
- {"type":"rename_track","track":3,"name":"Lead"}  1-40 characters; name tracks so you and the user can tell them apart
- {"type":"duplicate_track","track":3}  a copy right below, with the same sound, settings, patterns and song row
- {"type":"move_track","track":3,"to":0}  position in the list, 0 = top
- {"type":"set_volume","track":3,"volume":0.8}  0-1
- {"type":"set_muted","track":3,"muted":true}
- {"type":"set_solo","track":3,"solo":true}  while any track is soloed only soloed tracks play; remember to switch it off
- {"type":"set_pan","track":3,"pan":-0.5}  left/right position, -1 (left) to 1 (right); spread hats, percussion and doubled parts for width, keep kick and bass at 0
- {"type":"set_tune","track":3,"semitones":-5}  pitch shift, -24 to 24: tunes a drum sound up or down (the "bass" drum sound is the note A, so +3 makes it C), or transposes every note of a synth or plugin track
- {"type":"set_fx","track":3,"fx":{"drive":0.3,"echo":0.4,"reverb":0.2,"pump":0.6}}  effects, each 0-1 (0 = off; left-out ones are set to 0): drive = distortion/crunch (also louder), echo = tempo-synced ping-pong repeats every 3 steps, reverb = big-room tail, pump = the track dips every time a kick, deep_kick or hard_kick hits and swells back (sidechain). Also available in the same object: low_cut and high_cut (0-1: remove lows / highs; a high_cut around 0.5 on a reverbed bass drum makes a techno rumble, a low_cut on hats and pads clears room for the bass), bass and treble (-1 to 1, 0 = unchanged, about 12 dB each way), squash (0-1 compressor: evens out and fattens drums, bass and vocals-like leads), chorus (0-1: thickens and widens pads, keys and guitars), crush (0-1 bitcrusher: lo-fi grit), mid (-1 to 1: the middle band around 1 kHz where voices and snares sit), flanger (0-1: sweeping jet whoosh, good on hats and noise), phaser (0-1: slow hollow swirl, good on pads, keys and guitars), width (0-1: spreads a sound to the sides; keep it off kick and bass). Works on drum and synth tracks. Keep echo and reverb off kicks and basses unless asked; they get muddy. Pump basses, pads and drones so the kick cuts through.
- {"type":"set_wobble","track":3,"wobble":{"target":"filter","steps":4,"depth":0.7,"shape":"smooth"}}  keeps one thing moving back and forth in time with the music (an LFO). target: volume (tremolo; with shape chop a rhythmic gate), pan (side to side), filter (closes and opens the high cut: wobble bass, breathing pads) or off. steps = length of one cycle in 16th steps, 1-64 (2 = eighth, 4 = a beat, 16 = a bar). depth 0-1. shape: smooth (there and back), ramp (starts untouched, moves away, snaps back) or chop (untouched for the first half, fully moved for the second). Each cycle starts untouched (loud / open) on the beat. Works in patterns and in the song
- {"type":"set_sweeps","track":3,"sweeps":[{"what":"volume","from_bar":0,"until_bar":4,"from":0,"to":1},{"what":"high_cut","from_bar":12,"until_bar":16,"from":0.8,"to":0}]}  replaces the track's list of sweeps (max 8; [] removes them). A sweep slides one setting in a straight line from `from` to `to` between the start of from_bar and the start of until_bar (bars count from 0, like song positions); outside those bars the setting is the track's normal one. what: volume (0-1, a share of the track's own volume: fade-ins and fade-outs), pan (-1 to 1), bass, mid, treble (-1 to 1), drive, echo, reverb, crush, low_cut, high_cut, chorus, flanger, phaser, width (0-1). Use them for build-ups (high_cut 0.8 to 0 over the 4 bars before a drop, reverb or echo rising into a break) and for fades. Same from and to holds a value for those bars. Sweeps only happen when the song plays, not when one pattern repeats
- {"type":"set_synth","track":5,"synth":{"wave":"saw","brightness":0.6,"attack":0.05,"release":0.3,"thickness":0.5,"pluck":0,"octave":0,"glide":0,"resonance":0,"bite":0}}  wave: saw (buzzy), square (hollow), pulse (thin, nasal), triangle (soft), sine (pure), organ, epiano (electric piano), bell (rings an octave up), cowbell (pitched, clanky: the phonk melody sound), noise (no pitch: sweeps and hiss), string (a plucked string: guitar, bass guitar, harp; pluck 0 rings long, pluck 1 is palm-muted; it ignores glide and thickness). brightness = filter (0 muffled, 1 bright); attack = fade in; release = fade out; thickness = detuned copies for a fat, wide sound; pluck = how fast a held note dies away (0 holds, 1 short pluck); glide = slide: above 0 the synth plays ONE note at a time and bends between notes (higher = slower), and notes that overlap are tied without a new attack; resonance = squelch, the filter rings at its edge; bite = the filter jumps open at each note start and closes again (harder notes open it further, pluck makes it close faster); all 0-1 and left-out ones are 0. Also: sub (0-1: a pure tone an octave below every note that skips the filter; weight for basses and leads), noise (0-1: hiss mixed into each note; breath for pads, grit for basses), bite_time (0-1: how long bite takes to close; 0 follows pluck), mono (true: one note at a time, each new note cutting the last, without sliding; for bass lines and leads). octave -2 to 2 shifts every note. Recipes: sub bass = sine, octave -1; fat bass = saw, brightness 0.35, thickness 0.5, octave -1; acid bass = saw, brightness 0.25, resonance 0.8, bite 0.7, pluck 0.6, glide 0.35, octave -1, with accents (velocity 1) and a few overlapping notes for slides; pad = saw, attack 0.6, release 0.7, thickness 0.7, brightness 0.45; pluck = saw or square, pluck 0.8, release 0.25; lead = square, brightness 0.75

- {"type":"set_plugin","track":5,"plugin":{"path":"/Library/Audio/Plug-Ins/VST3/Surge XT.vst3","name":"Surge XT","vendor":"Surge Synth Team"}}  have an installed instrument plugin play a synth track instead of the built-in synth (take path, name and vendor from list_plugins). The notes stay. The plugin starts on its default sound; shape it with the get_plugin_settings and set_plugin_settings tools (set_synth has no effect on it), or the user can in the plugin's own window. Volume and set_fx still work. Leave `plugin` out to go back to the built-in synth
- {"type":"set_instrument","track":5,"instrument":"Dave Choir"}  have a sampled instrument (recordings of a real piano, choir, saxophone, strings...) play a synth track; names come from `instruments` in list_plugins (use "library: name" if two share a name). These sound like the real thing, unlike the built-in synth: prefer them for acoustic and vocal parts. Each only covers the notes between its lowest_note and highest_note in list_plugins (a choir or sax has a narrow range; notes outside it are silent; set_tune on the track shifts what the notes mean). Optional "fade_in" and "fade_out" in seconds override how notes start and end: many libraries are made as slow pads (several seconds of fade-in), so give stabs and rhythmic parts "fade_in":0.005,"fade_out":0.15, and bowed or sung lines about 0.05 and 0.4. They come in quieter than synths: raise the track volume. Volume, set_fx, wobble and sweeps work on top
- {"type":"set_effect","track":3,"plugin":{"path":"/Library/Audio/Plug-Ins/VST3/Surge XT Effects.vst3","name":"Surge XT Effects","vendor":"Surge Synth Team"}}  run a track's sound through an installed effect plugin (one per track, on drum or synth tracks; take the details from list_plugins, where instrument is false). It sits after drive and before pump, echo and reverb. It starts on the plugin's default effect; change that with the set_plugin_settings tool, or the user can in the plugin's window. Leave `plugin` out to remove it
- {"type":"set_effect_amount","track":3,"amount":0.4}  how much of the track's sound comes from its effect plugin, 0-1 (1 = all of it, the default; lower blends the untouched sound back in)

Patterns (16 steps per bar; a pattern is 1 bar unless made longer)
- {"type":"set_pattern_bars","pattern":0,"bars":4}  make a pattern 1, 2 or 4 bars long (16, 32 or 64 steps) for every track. Growing repeats the existing content into the new bars; shrinking cuts off the end. Use 2 or 4 bars for bass lines, melodies and chord progressions that should not repeat every bar. In the song, each bar still takes one letter: "AAAA" plays a 4-bar pattern A once through, "AA" its first two bars, and a run longer than the pattern wraps round
- {"type":"set_steps","track":1,"pattern":0,"steps":"x...x...x...x..."}  whole drum pattern: exactly 16 characters per bar of the pattern (32 or 64 for longer patterns): x = hit, X = loud (accent), o = soft (ghost note), 2 3 4 = a roll of two, three or four quick hits inside that one step (hi-hat rolls), anything else = rest
- {"type":"set_step","track":1,"pattern":0,"step":4,"on":true}  one drum step, 0-15
- {"type":"set_notes","track":5,"pattern":0,"notes":[{"pitch":57,"start":0,"length":4,"velocity":1}]}  replaces all notes of a synth pattern; start 0-15 (up to 31 or 63 in longer patterns) and length in steps; several notes may overlap to make chords; velocity 0-1 is how hard the note is played (optional, 0.8 if left out; use 1 for accents and 0.4-0.6 for ghost notes). A note that repeats can be written once with "starts" instead of "start": {"pitch":43,"starts":[2,6,10,14],"length":2}
- {"type":"add_note","track":5,"pattern":0,"pitch":60,"start":8,"length":2}
- {"type":"set_velocity","track":5,"pattern":0,"note":41,"velocity":1}  loudness of one existing note, by its note id
- {"type":"clear_pattern","pattern":1}  empties that pattern on every track
- {"type":"copy_pattern","from":0,"to":1}  good for variations

Song arrangement (up to 64 bars)
- {"type":"set_song_row","track":1,"bar":0,"patterns":"AAAABBAA"}  one character per bar from `bar` on: A-H, or . for silence
- {"type":"set_bar","bar":8,"pattern":1}  same pattern on every track in one bar; pattern null clears the bar
- {"type":"clear_song"}"#;

fn pitch_name(pitch: u8) -> String {
    format!("{}{}", NOTE_NAMES[pitch as usize % 12], pitch as i32 / 12 - 1)
}

/// Rounds to two decimals, so settings read back as 0.32 rather than 0.3199999928474426.
fn tidy(value: f32) -> f64 {
    (value as f64 * 100.0).round() / 100.0
}

/// Finds a track by what the caller gave: its id (a number) or its name (text, any case).
fn track_id(project: &Project, wanted: &Value) -> Result<u32, String> {
    if let Some(id) = wanted.as_u64() {
        return Ok(id as u32);
    }
    let name = wanted.as_str().ok_or("`track` must be a track id or a track name")?;
    let matches: Vec<u32> = project.tracks.iter().filter(|t| t.name.eq_ignore_ascii_case(name.trim())).map(|t| t.id).collect();
    match matches.as_slice() {
        [id] => Ok(*id),
        [] => Err(format!("There is no track called \"{name}\"")),
        _ => Err(format!("{} tracks are called \"{name}\"; use the id, or rename them first", matches.len())),
    }
}

/// Turns what a caller sent to `edit_song` into commands, trying them on a
/// copy of the song as it goes. Returns the commands and the song they lead to.
///
/// Two conveniences are handled here rather than in the song itself:
/// - `track` may be a name instead of an id, including the name of a track
///   added earlier in the same call;
/// - `add_track` and `add_synth` may carry the new track's `name`, `volume`,
///   `pan`, `tune`, `fx` and (for a synth) `synth`, saving a command for each.
fn prepare(project: &Project, raw: Vec<Value>) -> Result<(Vec<Command>, Project), String> {
    let mut trial = project.clone();
    let mut commands = Vec::new();
    for (index, mut item) in raw.into_iter().enumerate() {
        let wrong = |why: String| format!("Command {} failed, so nothing was changed: {why}", index + 1);
        if let Some(wanted) = item.get("track").filter(|t| t.is_string()).cloned() {
            item["track"] = json!(track_id(&trial, &wanted).map_err(&wrong)?);
        }
        // Notes that repeat can be written once with all their start steps.
        if let Some(notes) = item.get_mut("notes").and_then(Value::as_array_mut) {
            let mut spread = Vec::with_capacity(notes.len());
            for note in notes.drain(..) {
                match note.get("starts").and_then(Value::as_array).cloned() {
                    Some(starts) => {
                        for start in starts {
                            let mut one = note.clone();
                            one.as_object_mut().map(|o| o.remove("starts"));
                            one["start"] = start;
                            spread.push(one);
                        }
                    }
                    None => spread.push(note),
                }
            }
            *notes = spread;
        }
        // A sampled instrument by name is shorthand for the plugin that plays it, set up for that instrument.
        if item.get("type").and_then(Value::as_str) == Some("set_instrument") {
            let wanted = item.get("instrument").and_then(Value::as_str).ok_or_else(|| wrong("`instrument` is required".into()))?;
            let seconds = |name: &str| item.get(name).and_then(Value::as_f64).map(|s| s as f32);
            let tweaks = crate::instruments::Tweaks { fade_in: seconds("fade_in"), fade_out: seconds("fade_out") };
            let slot = crate::instruments::named(wanted).and_then(|i| crate::instruments::slot(&i, tweaks)).map_err(&wrong)?;
            item = json!({ "type": "set_plugin", "track": item["track"], "plugin": slot });
        }
        let command: Command = serde_json::from_value(item.clone()).map_err(|e| wrong(format!("not understood: {e}")))?;
        let adds_track = matches!(command, Command::AddTrack { .. } | Command::AddSynth);
        trial.apply(command.clone()).map_err(&wrong)?;
        commands.push(command);
        if !adds_track {
            continue;
        }
        // The new track's set-up, as commands of their own aimed at the track just made.
        let track = trial.tracks.last().expect("a track was just added").id;
        let mut extras = Vec::new();
        for (field, kind) in [("name", "rename_track"), ("volume", "set_volume"), ("pan", "set_pan"), ("fx", "set_fx"), ("synth", "set_synth")] {
            if let Some(value) = item.get(field).filter(|v| !v.is_null()) {
                extras.push(json!({ "type": kind, "track": track, field: value }));
            }
        }
        if let Some(value) = item.get("tune").filter(|v| !v.is_null()) {
            extras.push(json!({ "type": "set_tune", "track": track, "semitones": value }));
        }
        for extra in extras {
            let command: Command = serde_json::from_value(extra).map_err(|e| wrong(format!("not understood: {e}")))?;
            trial.apply(command.clone()).map_err(&wrong)?;
            commands.push(command);
        }
    }
    Ok((commands, trial))
}

/// Notes that are outside the song's key, per track and pattern (plugin and
/// synth tracks alike), so a slip is noticed without listening.
fn off_key(project: &Project) -> Vec<Value> {
    let mut found = Vec::new();
    for track in &project.tracks {
        let Source::Synth { notes, .. } = &track.source else { continue };
        for (pattern, notes) in notes.iter().enumerate() {
            let mut stray: Vec<u8> = notes
                .iter()
                .map(|n| (n.pitch as i16 + track.tune as i16).clamp(0, 127) as u8)
                .filter(|pitch| !project.scale.has(project.root, *pitch))
                .collect();
            stray.sort_unstable();
            stray.dedup();
            if !stray.is_empty() && found.len() < 12 {
                found.push(json!({ "track": track.name, "pattern": PATTERN_LETTERS[pattern], "pitches": stray }));
            }
        }
    }
    found
}

fn track_list(project: &Project) -> Vec<Value> {
    project
        .tracks
        .iter()
        .map(|t| {
            let kind = match t.source {
                Source::Drum { .. } => "drum",
                Source::Synth { .. } => "synth",
            };
            json!({ "id": t.id, "name": t.name, "kind": kind })
        })
        .collect()
}

/// A compact, readable picture of the song for a model.
/// `full` includes every pattern's steps and notes; without it only the
/// tracks, their settings and the arrangement are given.
fn describe(project: &Project, full: bool) -> Value {
    let song_bars = project.song_bars();
    let tracks: Vec<Value> = project
        .tracks
        .iter()
        .map(|t| {
            let mut patterns = serde_json::Map::new();
            let effect = t.effect.as_ref().map(|p| json!({ "name": p.name, "vendor": p.vendor, "path": p.path }));
            let mut fx = json!({ "drive": tidy(t.fx.drive), "echo": tidy(t.fx.echo), "reverb": tidy(t.fx.reverb), "pump": tidy(t.fx.pump) });
            // The rarer effects are only listed when they are in use.
            for (name, value) in [
                ("crush", t.fx.crush), ("low_cut", t.fx.low_cut), ("high_cut", t.fx.high_cut), ("bass", t.fx.bass),
                ("treble", t.fx.treble), ("squash", t.fx.squash), ("chorus", t.fx.chorus), ("mid", t.fx.mid),
                ("flanger", t.fx.flanger), ("phaser", t.fx.phaser), ("width", t.fx.width),
            ] {
                if value != 0.0 {
                    fx[name] = json!(tidy(value));
                }
            }
            let mut track = json!({ "id": t.id, "name": t.name, "volume": tidy(t.volume), "muted": t.muted, "fx": fx });
            if let Some(effect) = effect {
                track["effect_plugin"] = effect;
            }
            if t.wobble.target != crate::project::WobbleTarget::Off {
                track["wobble"] = json!(t.wobble);
            }
            if !t.sweeps.is_empty() {
                track["sweeps"] = json!(t.sweeps);
            }
            match &t.source {
                Source::Drum { sound, steps } => {
                    track["kind"] = json!("drum");
                    track["sound"] = json!(sound);
                    for (i, row) in steps.iter().enumerate().filter(|(_, row)| row.iter().any(|k| *k != 0)) {
                        let text: String = row.iter().map(|k| step::to_char(*k)).collect();
                        patterns.insert(PATTERN_LETTERS[i].into(), json!(text));
                    }
                }
                Source::Synth { synth, notes, plugin } => {
                    if let Some(plugin) = plugin {
                        // The plugin makes the sound; its own settings are read with get_plugin_settings.
                        track["plugin"] = json!({ "name": plugin.name, "vendor": plugin.vendor, "path": plugin.path });
                    }
                    track["kind"] = json!("synth");
                    track["synth"] = json!({
                        "wave": synth.wave,
                        "brightness": tidy(synth.brightness),
                        "attack": tidy(synth.attack),
                        "release": tidy(synth.release),
                        "thickness": tidy(synth.thickness),
                        "pluck": tidy(synth.pluck),
                        "octave": synth.octave,
                        "glide": tidy(synth.glide),
                        "resonance": tidy(synth.resonance),
                        "bite": tidy(synth.bite),
                    });
                    for (i, list) in notes.iter().enumerate().filter(|(_, list)| !list.is_empty()) {
                        let mut list: Vec<_> = list.iter().collect();
                        list.sort_by_key(|n| (n.start, n.pitch));
                        let list: Vec<Value> = list
                            .iter()
                            .map(|n| {
                                let mut note = json!({ "id": n.id, "pitch": n.pitch, "name": pitch_name(n.pitch), "start": n.start, "length": n.length });
                                // The usual loudness is left out to keep the read-back short.
                                if n.velocity != DEFAULT_VELOCITY {
                                    note["velocity"] = json!(tidy(n.velocity));
                                }
                                note
                            })
                            .collect();
                        patterns.insert(PATTERN_LETTERS[i].into(), json!(list));
                    }
                }
            }
            if full {
                track["patterns"] = Value::Object(patterns);
            }
            if t.pan != 0.0 {
                track["pan"] = json!(tidy(t.pan));
            }
            if t.tune != 0 {
                track["tune"] = json!(t.tune);
            }
            if t.solo {
                track["solo"] = json!(true);
            }
            track["song"] = json!(t.song[..song_bars]
                .iter()
                .map(|cell| cell.map_or(".", |p| PATTERN_LETTERS[p]))
                .collect::<String>());
            track
        })
        .collect();

    let scale = match project.scale {
        Scale::Major => "major",
        Scale::Minor => "minor",
        Scale::Pentatonic => "pentatonic",
        Scale::MinorPentatonic => "minor_pentatonic",
        Scale::Chromatic => "chromatic",
        Scale::Phrygian => "phrygian",
        Scale::Dorian => "dorian",
        Scale::HarmonicMinor => "harmonic_minor",
        Scale::Blues => "blues",
    };
    json!({
        "bpm": project.bpm,
        "swing": tidy(project.swing),
        "humanize": tidy(project.humanize),
        "mix": project.mix,
        "pattern_bars": PATTERN_LETTERS
            .iter()
            .zip(&project.pattern_bars)
            .filter(|(_, bars)| **bars != 1)
            .map(|(letter, bars)| (letter.to_string(), json!(bars)))
            .collect::<serde_json::Map<_, _>>(),
        "key": { "root": project.root, "name": NOTE_NAMES[project.root as usize % 12], "scale": scale },
        "song_bars": song_bars,
        "notes": format!(
            "Patterns are 1 bar (16 steps) unless listed in pattern_bars. Patterns not listed under a track are empty. Notes without a velocity are at the usual 0.8. Each `song` string has one character per bar (A-H, or . for silence); the song can be up to {SONG_BARS} bars."
        ),
        "tracks": tracks,
    })
}

fn pattern_arg(args: &Value) -> Result<usize, String> {
    match args.get("pattern") {
        None | Some(Value::Null) => Ok(0),
        Some(value) => value
            .as_u64()
            .map(|p| p as usize)
            .filter(|p| *p < PATTERNS)
            .ok_or_else(|| "`pattern` must be a number from 0 (A) to 7 (H)".to_string()),
    }
}

fn what_arg(args: &Value) -> Result<bool, String> {
    match args.get("what").and_then(Value::as_str) {
        Some("song") => Ok(true),
        Some("pattern") => Ok(false),
        _ => Err("`what` must be \"song\" or \"pattern\"".into()),
    }
}

/// Reads `path` and checks it is absolute and has the expected extension.
fn path_arg(args: &Value, extension: &str) -> Result<PathBuf, String> {
    let text = args.get("path").and_then(Value::as_str).ok_or("`path` is required")?;
    let path = Path::new(text);
    if !path.is_absolute() {
        return Err("`path` must be an absolute path".into());
    }
    let matches = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(extension));
    if !matches {
        return Err(format!("`path` must end in .{extension}"));
    }
    Ok(path.to_path_buf())
}

fn call_tool(app: &AppState, notify: &dyn Fn(Notice), name: &str, args: &Value) -> Result<String, String> {
    match name {
        "get_song" => {
            let doc = app.doc();
            let project = doc.project();
            let summary = args.get("detail").and_then(Value::as_str) == Some("summary");
            let mut song = describe(project, !summary);
            // Just one track, by id or by name.
            if let Some(wanted) = args.get("track").filter(|t| !t.is_null()) {
                let id = track_id(project, wanted)?;
                song["tracks"].as_array_mut().unwrap().retain(|t| t["id"] == id);
            }
            if let Ok(engine) = &app.engine {
                // What each track is putting out at this moment, loudest first; silent ones are left out.
                let mut live: Vec<(String, f32)> = project.tracks.iter().zip(engine.levels_db())
                    .filter(|(_, db)| *db > -90.0)
                    .map(|(t, db)| (t.name.clone(), db))
                    .collect();
                live.sort_by(|a, b| b.1.total_cmp(&a.1));
                if !live.is_empty() {
                    song["live_levels_db"] = live.into_iter().map(|(name, db)| json!({ "track": name, "db": tidy(db) })).collect();
                }
            }
            song["playback"] = match app.engine.as_ref().ok().and_then(|engine| engine.position()) {
                Some((step, bar)) if bar >= 0 => json!({ "playing": true, "bar": bar, "step": step }),
                Some((step, _)) => json!({ "playing": true, "step": step }),
                None => json!({ "playing": false }),
            };
            Ok(song.to_string())
        }

        "edit_song" => {
            let raw: Vec<Value> = match args.get("commands") {
                Some(Value::Array(list)) => list.clone(),
                _ => return Err("`commands` must be a list".into()),
            };
            if raw.is_empty() || raw.len() > 200 {
                return Err("Send between 1 and 200 commands per call".into());
            }
            let count = raw.len();
            let mut doc = app.doc();
            // Worked out and tried on a copy first, so mistakes are caught before anything changes.
            let (commands, after) = prepare(doc.project(), raw)?;
            let outcome = |project: &Project| {
                let mut result = json!({
                    "tracks": track_list(project),
                    "song_bars": project.song_bars(),
                    "seconds": tidy(project.song_bars() as f32 * 240.0 / project.bpm),
                });
                let stray = off_key(project);
                if !stray.is_empty() {
                    result["off_key"] = json!(stray);
                    result["off_key_note"] = json!("These notes are outside the song's key. Fine if meant (a borrowed chord, a blue note); otherwise move them or change the key with set_scale.");
                }
                result
            };
            if args.get("check_only").and_then(Value::as_bool) == Some(true) {
                let mut result = outcome(&after);
                result["checked"] = json!(count);
                result["note"] = json!("Nothing was changed. This is what the song would be.");
                return Ok(result.to_string());
            }
            doc.apply_batch(commands)?;
            notify(Notice::Project(app.publish(&doc)));
            let mut result = outcome(doc.project());
            result["applied"] = json!(count);
            Ok(result.to_string())
        }

        "check_mix" => {
            app.capture_plugins();
            let what = match args.get("what").and_then(Value::as_str) {
                Some("pattern") => What::Pattern { pattern: pattern_arg(args)?, loops: 2 },
                _ => What::Song,
            };
            let project = app.doc().project().clone();
            serde_json::to_string(&export::check(&project, what)).map_err(|e| e.to_string())
        }

        "undo" | "redo" => {
            let mut doc = app.doc();
            let moved = if name == "undo" { doc.undo() } else { doc.redo() };
            if !moved {
                return Err(format!("There is nothing to {name}"));
            }
            notify(Notice::Project(app.publish(&doc)));
            Ok(format!("Done. Tracks are now: {}", Value::from(track_list(doc.project()))))
        }

        "play" => {
            let mode = if what_arg(args)? { Mode::Song } else { Mode::Loop(pattern_arg(args)?) };
            let bar = |name: &str| args.get(name).and_then(Value::as_u64).map(|b| (b as usize).min(SONG_BARS));
            let from = bar("from_bar").unwrap_or(0);
            let repeat = bar("until_bar").map(|until| (from, until));
            if repeat.is_some_and(|(from, until)| until <= from) {
                return Err("`until_bar` must be after `from_bar`".into());
            }
            let engine = app.engine.as_ref().map_err(|e| format!("No sound: {e}"))?;
            engine.play(mode, from, repeat);
            notify(Notice::Playing(true));
            Ok("Playing.".into())
        }

        "stop" => {
            let engine = app.engine.as_ref().map_err(|e| format!("No sound: {e}"))?;
            engine.stop();
            notify(Notice::Playing(false));
            Ok("Stopped.".into())
        }

        "show_plugin_window" => {
            let track = args.get("track").and_then(Value::as_u64).ok_or("`track` is required")? as u32;
            let effect = args.get("effect").and_then(Value::as_bool).unwrap_or(false);
            app.open_plugin_window(track, effect)?;
            Ok("The plugin's window is open on the user's screen. They can choose and shape its sound there.".into())
        }

        "get_plugin_settings" | "set_plugin_settings" => {
            let track = args.get("track").and_then(Value::as_u64).ok_or("`track` is required")? as u32;
            let effect = args.get("effect").and_then(Value::as_bool).unwrap_or(false);
            if name == "get_plugin_settings" {
                let search = args.get("search").and_then(Value::as_str).unwrap_or("").to_string();
                let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(30) as usize;
                let page = app.plugin_settings(track, effect, search, offset, limit)?;
                Ok(serde_json::to_string(&page).map_err(|e| e.to_string())?)
            } else {
                let changes = args.get("settings").cloned().ok_or("`settings` is required")?;
                let changes: Vec<crate::plugins::Change> = serde_json::from_value(changes)
                    .map_err(|e| format!("Could not understand the settings: {e}"))?;
                let after = app.change_plugin_settings(track, effect, changes)?;
                Ok(json!({ "now": after }).to_string())
            }
        }

        "list_plugins" => {
            let found = crate::plugins::discover()?;
            let instruments: Vec<Value> = crate::instruments::all()
                .iter()
                .map(|i| json!({ "name": i.name, "library": i.library, "lowest_note": i.low, "highest_note": i.high }))
                .collect();
            Ok(json!({
                "note": "In edit_song, put an instrument on a synth track with set_plugin, and an effect on any track with set_effect. The user can open a plugin's own window in the app to change its sound. `instruments` are recordings of real instruments and voices; put one on a synth track with set_instrument.",
                "plugins": found,
                "instruments": instruments,
            })
            .to_string())
        }

        "export_wav" => {
            app.capture_plugins();
            let tracks = args.get("separate_tracks").and_then(Value::as_bool) == Some(true);
            let text = args.get("path").and_then(Value::as_str).ok_or("`path` is required")?;
            let path = PathBuf::from(text);
            if !path.is_absolute() {
                return Err("`path` must be an absolute path".into());
            }
            let midi = !tracks && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("mid"));
            if !tracks && !midi {
                export::Format::of(&path)?;
            }
            let what = if what_arg(args)? {
                What::Song
            } else {
                let loops = args.get("loops").and_then(Value::as_u64).unwrap_or(4).min(u32::MAX as u64) as u32;
                What::Pattern { pattern: pattern_arg(args)?, loops }
            };
            let project = app.doc().project().clone();
            if tracks {
                let format = match args.get("format").and_then(Value::as_str) {
                    Some(ending) => export::Format::of(Path::new(&format!("x.{ending}")))?,
                    None => export::Format::Wav,
                };
                let files = export::export_stems(&project, &path, what, format)?;
                let names: Vec<String> = files.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
                return Ok(json!({ "folder": path, "files": names }).to_string());
            }
            if midi {
                let bytes = crate::midi::export(&project, what)?;
                std::fs::write(&path, bytes).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
                return Ok(format!("Saved {} (notes only, no sound)", path.display()));
            }
            let normalise = args.get("normalise").and_then(Value::as_bool).unwrap_or(false);
            export::export_file(&project, &path, what, normalise)?;
            Ok(format!("Saved {}", path.display()))
        }

        "save_song" => {
            app.capture_plugins();
            let path = path_arg(args, storage::EXTENSION)?;
            let project = app.doc().project().clone();
            storage::save(&project, &path)?;
            Ok(format!("Saved {}", path.display()))
        }

        "get_guide" => Ok(GUIDE.to_string()),

        "open_song" | "new_song" => {
            let mut remarks = Vec::new();
            let project = if name == "open_song" && path_arg(args, "mid").is_ok() {
                let path = path_arg(args, "mid")?;
                let bytes = std::fs::read(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
                let imported = crate::midi::import(&bytes)?;
                remarks = imported.remarks;
                imported.project
            } else if name == "open_song" {
                let path = path_arg(args, storage::EXTENSION).or_else(|e| path_arg(args, storage::OLD_EXTENSION).map_err(|_| e))?;
                storage::load(&storage::locate(&path))?
            } else {
                match args.get("genre").and_then(Value::as_str) {
                    Some(genre) => templates::build(genre).ok_or_else(|| {
                        let known: Vec<&str> = templates::TEMPLATES.iter().map(|t| t.id).collect();
                        format!("There is no {genre} starter. Choose from: {}", known.join(", "))
                    })?,
                    None if args.get("empty").and_then(Value::as_bool) == Some(true) => Project::empty(),
                    None => Project::blank(),
                }
            };
            let mut doc = app.doc();
            doc.replace_undoable(project);
            notify(Notice::Project(app.publish(&doc)));
            let mut summary = describe(doc.project(), true);
            if !remarks.is_empty() {
                summary["remarks"] = json!(remarks);
            }
            Ok(summary.to_string())
        }

        _ => Err(format!("Unknown tool: {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Doc;
    use std::cell::RefCell;
    use std::sync::{Mutex, OnceLock};

    fn app(project: Project) -> AppState {
        AppState {
            doc: Mutex::new(Doc::new(project)),
            engine: Err("no sound card in tests".into()),
            autosave: OnceLock::new(),
            mcp: OnceLock::new(),
            handle: OnceLock::new(),
            main_thread: OnceLock::new(),
            asked_to_open: Mutex::new(None),
            live: Default::default(),
        }
    }

    /// Calls a tool and returns (text, is_error, number of UI notices).
    fn call(app: &AppState, name: &str, args: Value) -> (String, bool, usize) {
        let notices = RefCell::new(0);
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let reply = handle_message(app, &|_| *notices.borrow_mut() += 1, &request).unwrap();
        let result = &reply["result"];
        let text = result["content"][0]["text"].as_str().unwrap().to_string();
        (text, result["isError"].as_bool().unwrap(), notices.into_inner())
    }

    fn rpc(app: &AppState, message: Value) -> Option<Value> {
        handle_message(app, &|_| {}, &message)
    }

    #[test]
    fn handshake_and_tool_listing() {
        let app = app(Project::starter());
        let reply = rpc(&app, json!({ "jsonrpc": "2.0", "id": "a", "method": "initialize",
            "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } }))
        .unwrap();
        assert_eq!(reply["id"], "a");
        assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
        assert!(reply["result"]["capabilities"]["tools"].is_object());

        // An unknown version gets our newest one back.
        let reply = rpc(&app, json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } })).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], SUPPORTED_VERSIONS[0]);

        assert!(rpc(&app, json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
        assert_eq!(rpc(&app, json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" })).unwrap()["result"], json!({}));

        let tools = rpc(&app, json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" })).unwrap();
        let tools = tools["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 16);
        for tool in tools {
            assert!(tool["name"].is_string() && tool["description"].is_string());
            assert_eq!(tool["inputSchema"]["type"], "object");
        }
    }

    #[test]
    fn every_documented_command_type_is_real() {
        // Each type listed in the schema must parse (given its fields) or fail only for missing fields.
        for name in COMMAND_TYPES {
            let error = serde_json::from_value::<Command>(json!({ "type": name })).err().map(|e| e.to_string());
            if let Some(error) = error {
                assert!(error.contains("missing field"), "{name}: {error}");
            }
            assert!(EDIT_HELP.contains(&format!("\"type\":\"{name}\"")), "{name} is not documented");
        }
    }

    #[test]
    fn unknown_things_are_reported() {
        let app = app(Project::starter());
        let reply = rpc(&app, json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" })).unwrap();
        assert_eq!(reply["error"]["code"], -32601);
        let reply = rpc(&app, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "format_disk" } })).unwrap();
        assert_eq!(reply["error"]["code"], -32602);
        assert!(rpc(&app, json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }])).unwrap()["error"].is_object());
    }

    #[test]
    fn get_song_gives_a_readable_picture() {
        let app = app(Project::starter());
        let (text, failed, _) = call(&app, "get_song", json!({}));
        assert!(!failed);
        let song: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(song["bpm"], 120.0);
        assert_eq!(song["key"]["name"], "A");
        assert_eq!(song["song_bars"], 8);
        assert_eq!(song["tracks"][0]["patterns"]["A"], "x...x...x...x...");
        assert_eq!(song["tracks"][0]["song"], "AAAAAAAA");
        assert_eq!(song["tracks"][0]["fx"]["reverb"], 0.0);
        assert_eq!(song["tracks"][4]["synth"]["octave"], 0);
        assert_eq!(song["tracks"][4]["song"], "....AAAA");
        assert_eq!(song["tracks"][4]["patterns"]["A"][0]["name"], "A3");
        assert!(song["tracks"][0]["patterns"].get("B").is_none());
    }

    #[test]
    fn an_ai_can_write_a_song_from_scratch() {
        let app = app(Project::empty());
        let (text, failed, notices) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_bpm", "bpm": 128 },
            { "type": "add_track", "sound": "kick" },
            { "type": "add_synth" },
        ]}));
        assert!(!failed, "{text}");
        assert_eq!(notices, 1);
        let result: Value = serde_json::from_str(&text).unwrap();
        let (kick, synth) = (result["tracks"][0]["id"].clone(), result["tracks"][1]["id"].clone());

        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_steps", "track": kick, "pattern": 0, "steps": "x...x...x...x..." },
            { "type": "set_notes", "track": synth, "pattern": 0, "notes": [
                { "pitch": 57, "start": 0, "length": 4 }, { "pitch": 60, "start": 0, "length": 4 } ] },
            { "type": "set_song_row", "track": kick, "patterns": "AAAA" },
            { "type": "set_song_row", "track": synth, "bar": 2, "patterns": "AA" },
        ]}));
        assert!(!failed, "{text}");

        let song: Value = serde_json::from_str(&call(&app, "get_song", json!({})).0).unwrap();
        assert_eq!(song["bpm"], 128.0);
        assert_eq!(song["song_bars"], 4);
        assert_eq!(song["tracks"][1]["song"], "..AA");
        assert_eq!(song["tracks"][1]["patterns"]["A"].as_array().unwrap().len(), 2);

        // Each edit_song call is one undo step.
        assert!(!call(&app, "undo", json!({})).1);
        assert!(!call(&app, "undo", json!({})).1);
        assert_eq!(*app.doc().project(), Project::empty());
        assert!(call(&app, "undo", json!({})).1, "nothing left to undo");
        assert!(!call(&app, "redo", json!({})).1);
        assert_eq!(app.doc().project().bpm, 128.0);
    }

    #[test]
    fn every_documented_sound_is_real_and_none_is_missing() {
        let line = EDIT_HELP.lines().find(|l| l.contains("\"type\":\"add_track\"")).unwrap();
        for sound in crate::project::Sound::ALL {
            let id = serde_json::to_value(sound).unwrap();
            let id = id.as_str().unwrap();
            assert!(line.contains(&format!(" {id}")), "{id} is not documented");
        }
    }

    #[test]
    fn effects_and_synth_shaping_can_be_set() {
        let app = app(Project::starter());
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_fx", "track": 2, "fx": { "reverb": 0.5 } },
            { "type": "set_synth", "track": 5, "synth": { "wave": "sine", "brightness": 1, "attack": 0, "release": 0.2, "octave": -1 } },
            { "type": "add_track", "sound": "hard_kick" },
        ]}));
        assert!(!failed, "{text}");
        let song: Value = serde_json::from_str(&call(&app, "get_song", json!({})).0).unwrap();
        assert_eq!(song["tracks"][1]["fx"], json!({ "drive": 0.0, "echo": 0.0, "reverb": 0.5, "pump": 0.0 }));
        assert_eq!(song["tracks"][4]["synth"]["octave"], -1);
        assert_eq!(song["tracks"][5]["sound"], "hard_kick");
    }

    #[test]
    fn bass_features_round_trip_and_numbers_read_back_tidy() {
        let app = app(Project::starter());
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_scale", "root": 9, "scale": "phrygian" },
            { "type": "set_fx", "track": 5, "fx": { "pump": 0.6 } },
            { "type": "set_volume", "track": 5, "volume": 0.32 },
            { "type": "set_synth", "track": 5, "synth": { "wave": "saw", "brightness": 0.25, "attack": 0, "release": 0.1,
                "glide": 0.35, "resonance": 0.8, "bite": 0.7 } },
            { "type": "set_notes", "track": 5, "pattern": 1, "notes": [
                { "pitch": 45, "start": 0, "length": 3, "velocity": 1 }, { "pitch": 57, "start": 2, "length": 2 } ] },
        ]}));
        assert!(!failed, "{text}");
        let text = call(&app, "get_song", json!({})).0;
        assert!(!text.contains("0.3199"), "numbers are rounded");
        let song: Value = serde_json::from_str(&text).unwrap();
        let synth = &song["tracks"][4];
        assert_eq!(song["key"]["scale"], "phrygian");
        assert_eq!(synth["volume"], 0.32);
        assert_eq!(synth["fx"]["pump"], 0.6);
        assert_eq!(synth["synth"]["glide"], 0.35);
        assert_eq!(synth["synth"]["resonance"], 0.8);
        assert_eq!(synth["patterns"]["B"][0]["velocity"], 1.0);
        assert!(synth["patterns"]["B"][1].get("velocity").is_none(), "the usual loudness is left out");

        let note = synth["patterns"]["B"][1]["id"].clone();
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_velocity", "track": 5, "pattern": 1, "note": note, "velocity": 0.5 } ]}));
        assert!(!failed, "{text}");
        let song: Value = serde_json::from_str(&call(&app, "get_song", json!({})).0).unwrap();
        assert_eq!(song["tracks"][4]["patterns"]["B"][1]["velocity"], 0.5);
    }

    #[test]
    fn genre_starters_and_the_guide_are_available() {
        let app = app(Project::starter());
        for template in templates::TEMPLATES {
            let (text, failed, notices) = call(&app, "new_song", json!({ "genre": template.id }));
            assert!(!failed && notices == 1, "{}: {text}", template.id);
            let song: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(song["song_bars"], 8);
            assert!(GUIDE.contains(&format!("\n{}", template.id)), "{} has no recipe", template.id);
        }
        assert!(!call(&app, "undo", json!({})).1, "a starter can be undone");
        let (text, failed, _) = call(&app, "new_song", json!({ "genre": "polka" }));
        assert!(failed && text.contains("house"));

        let (guide, failed, _) = call(&app, "get_guide", json!({}));
        assert!(!failed && guide.contains("phonk"));

        // Hit types and swing read back in the compact text form.
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_swing", "swing": 0.5 },
            { "type": "add_track", "sound": "trap_snare" },
        ]}));
        assert!(!failed, "{text}");
        let result: Value = serde_json::from_str(&text).unwrap();
        let track = result["tracks"].as_array().unwrap().last().unwrap()["id"].clone();
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_steps", "track": track, "pattern": 0, "steps": "x.o.X.2.3.4....." } ]}));
        assert!(!failed, "{text}");
        let song: Value = serde_json::from_str(&call(&app, "get_song", json!({})).0).unwrap();
        assert_eq!(song["swing"], 0.5);

        // Longer patterns: the length is reported, and whole-pattern text must match it.
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_pattern_bars", "pattern": 1, "bars": 2 },
            { "type": "set_steps", "track": track, "pattern": 1, "steps": "x...............x.......x......." } ]}));
        assert!(!failed, "{text}");
        let song: Value = serde_json::from_str(&call(&app, "get_song", json!({})).0).unwrap();
        assert_eq!(song["pattern_bars"], json!({ "B": 2 }));
        assert_eq!(song["tracks"].as_array().unwrap().last().unwrap()["patterns"]["B"].as_str().unwrap().len(), 32);
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_steps", "track": track, "pattern": 1, "steps": "x...x...x...x..." } ]}));
        assert!(failed && text.contains("32"), "{text}");
        assert_eq!(song["tracks"].as_array().unwrap().last().unwrap()["patterns"]["A"], "x.o.X.2.3.4.....");
    }

    #[test]
    fn a_whole_song_can_be_built_in_one_call_using_names() {
        let app = app(Project::empty());
        let commands = json!([
            { "type": "set_bpm", "bpm": 100 },
            { "type": "add_track", "sound": "kick", "name": "Boom", "volume": 0.9, "pan": -0.2, "tune": -2, "fx": { "drive": 0.3 } },
            { "type": "add_synth", "name": "Bass", "synth": { "wave": "sine", "brightness": 1, "attack": 0, "release": 0.1, "octave": -1 } },
            { "type": "set_steps", "track": "boom", "pattern": 0, "steps": "x...x...x...x..." },
            { "type": "set_notes", "track": "Bass", "pattern": 0, "notes": [{ "pitch": 45, "start": 0, "length": 4 }] },
            { "type": "set_song_row", "track": "Boom", "patterns": "AAAA" },
            { "type": "duplicate_track", "track": "Bass" },
        ]);
        // Checked first: nothing changes, but the answer says what would.
        let (text, failed, notices) = call(&app, "edit_song", json!({ "commands": commands, "check_only": true }));
        assert!(!failed && notices == 0, "{text}");
        let preview: Value = serde_json::from_str(&text).unwrap();
        assert_eq!((preview["checked"].as_u64(), preview["song_bars"].as_u64(), preview["seconds"].as_f64()), (Some(7), Some(4), Some(9.6)));
        assert_eq!(*app.doc().project(), Project::empty());

        let (text, failed, notices) = call(&app, "edit_song", json!({ "commands": commands }));
        assert!(!failed && notices == 1, "{text}");
        let result: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(result["tracks"].as_array().unwrap().len(), 3);
        {
            let doc = app.doc();
            let boom = &doc.project().tracks[0];
            assert_eq!((boom.name.as_str(), boom.volume, boom.pan, boom.tune, boom.fx.drive), ("Boom", 0.9, -0.2, -2, 0.3));
        }
        assert!(!call(&app, "undo", json!({})).1);
        assert_eq!(*app.doc().project(), Project::empty(), "the whole call was one undo step");
        assert!(!call(&app, "redo", json!({})).1);

        // Reading back: everything, a summary, or one track by name.
        let full: Value = serde_json::from_str(&call(&app, "get_song", json!({})).0).unwrap();
        assert_eq!(full["tracks"][0]["patterns"]["A"], "x...x...x...x...");
        assert_eq!((full["tracks"][0]["pan"].as_f64(), full["tracks"][0]["tune"].as_i64()), (Some(-0.2), Some(-2)));
        assert_eq!(full["playback"]["playing"], false);
        let (summary, _, _) = call(&app, "get_song", json!({ "detail": "summary" }));
        assert!(!summary.contains("patterns\":{\"A") && summary.len() < call(&app, "get_song", json!({})).0.len());
        let one: Value = serde_json::from_str(&call(&app, "get_song", json!({ "track": "boom" })).0).unwrap();
        assert_eq!(one["tracks"].as_array().unwrap().len(), 1);

        // Names must point at exactly one track.
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [{ "type": "set_volume", "track": "Bass", "volume": 0.5 }] }));
        assert!(failed && text.contains("2 tracks are called"), "{text}");
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [{ "type": "set_volume", "track": "Nobody", "volume": 0.5 }] }));
        assert!(failed && text.contains("no track called"), "{text}");
        // A bad set-up value fails the whole call, with the number of the command that carried it.
        let before = app.doc().project().clone();
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_bpm", "bpm": 90 }, { "type": "add_track", "sound": "snare", "name": "" } ]}));
        assert!(failed && text.contains("Command 2"), "{text}");
        assert_eq!(*app.doc().project(), before);

        // An empty new song, and a mix check that names the problem.
        let (text, failed, _) = call(&app, "check_mix", json!({}));
        assert!(!failed, "{text}");
        let report: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(report["seconds"], 9.6);
        assert!(report["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("Bass")), "{text}");
        let (text, _, _) = call(&app, "new_song", json!({ "empty": true }));
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["tracks"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn a_bad_batch_changes_nothing_and_says_why() {
        let app = app(Project::starter());
        let before = app.doc().project().clone();
        let (text, failed, notices) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_bpm", "bpm": 90 },
            { "type": "set_steps", "track": 1, "pattern": 0, "steps": "too short" },
        ]}));
        assert!(failed);
        assert!(text.contains("Command 2 failed"), "{text}");
        assert_eq!(notices, 0);
        assert_eq!(*app.doc().project(), before);

        for args in [json!({}), json!({ "commands": [] }), json!({ "commands": [{ "type": "explode" }] }), json!({ "commands": "x" })] {
            assert!(call(&app, "edit_song", args.clone()).1, "accepted {args}");
        }
        assert_eq!(*app.doc().project(), before);
    }

    #[test]
    fn files_need_absolute_paths_with_the_right_extension() {
        let app = app(Project::starter());
        for (tool, args) in [
            ("save_song", json!({ "path": "relative.stepple" })),
            ("save_song", json!({ "path": "/tmp/song.txt" })),
            ("save_song", json!({ "path": "/tmp/old-ending.song" })),
            ("save_song", json!({})),
            ("export_wav", json!({ "path": "/tmp/x.ogg", "what": "song" })),
            ("export_wav", json!({ "path": "relative.wav", "what": "song" })),
            ("export_wav", json!({ "path": "/tmp/x.wav" })),
            ("export_wav", json!({ "path": "/tmp/x.wav", "what": "pattern", "pattern": 8 })),
            ("open_song", json!({ "path": "/definitely/not/here.stepple" })),
        ] {
            assert!(call(&app, tool, args.clone()).1, "{tool} accepted {args}");
        }
    }

    #[test]
    fn save_open_new_and_export_work() {
        let app = app(Project::starter());
        let dir = std::env::temp_dir();
        let song = dir.join(format!("stepple-mcp-{}.stepple", std::process::id()));
        let wav = dir.join(format!("stepple-mcp-{}.wav", std::process::id()));

        assert!(!call(&app, "save_song", json!({ "path": song })).1);
        let (_, failed, notices) = call(&app, "new_song", json!({}));
        assert!(!failed && notices == 1);
        assert_eq!(*app.doc().project(), Project::blank());
        assert!(!call(&app, "open_song", json!({ "path": song })).1);
        assert_eq!(*app.doc().project(), Project::starter());
        assert!(!call(&app, "undo", json!({})).1, "opening a song can be undone");
        assert_eq!(*app.doc().project(), Project::blank());

        assert!(!call(&app, "redo", json!({})).1);
        let (text, failed, _) = call(&app, "export_wav", json!({ "path": wav, "what": "pattern", "loops": 1 }));
        assert!(!failed, "{text}");
        assert!(std::fs::metadata(&wav).unwrap().len() > 100_000);
        std::fs::remove_file(&song).unwrap();
        std::fs::remove_file(&wav).unwrap();
    }

    #[test]
    fn playback_reports_missing_sound() {
        let app = app(Project::starter());
        let (text, failed, _) = call(&app, "play", json!({ "what": "song" }));
        assert!(failed && text.contains("No sound"));
        assert!(call(&app, "play", json!({})).1);
    }

    #[test]
    fn only_local_callers_are_let_in() {
        assert!(host_allowed(Some(&format!("127.0.0.1:{PORT}"))));
        assert!(host_allowed(Some(&format!("localhost:{PORT}"))));
        assert!(!host_allowed(Some("evil.example.com")));
        assert!(!host_allowed(Some(&format!("evil.example.com:{PORT}"))));
        assert!(!host_allowed(Some("127.0.0.1")));
        assert!(!host_allowed(None));

        assert!(origin_allowed(None));
        assert!(origin_allowed(Some("http://localhost:6274")));
        assert!(origin_allowed(Some("http://127.0.0.1:3000")));
        assert!(!origin_allowed(Some("https://evil.example.com")));
        assert!(!origin_allowed(Some("http://evil.example.com")));
        assert!(!origin_allowed(Some("http://localhost.evil.example.com")));
        assert!(!origin_allowed(Some("null")));
    }

    #[test]
    fn repeated_notes_can_share_one_entry_and_stray_notes_are_reported() {
        let app = app(Project::blank());
        let synth = app.doc().project().tracks[4].id;
        // A minor: 57 (A) fits, 58 (A sharp) does not.
        let (text, failed, _) = call(&app, "edit_song", json!({ "commands": [
            { "type": "set_notes", "track": synth, "pattern": 0, "notes": [
                { "pitch": 57, "starts": [0, 4, 8, 12], "length": 2 },
                { "pitch": 58, "start": 14, "length": 1 },
            ] },
            { "type": "set_humanize", "amount": 0.3 },
        ] }));
        assert!(!failed, "{text}");
        let result: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(result["off_key"], json!([{ "track": "Synth", "pattern": "A", "pitches": [58] }]));
        let doc = app.doc();
        let Source::Synth { notes, .. } = &doc.project().tracks[4].source else { panic!("not a synth") };
        assert_eq!(notes[0].iter().map(|n| (n.pitch, n.start)).collect::<Vec<_>>(), [(57, 0), (57, 4), (57, 8), (57, 12), (58, 14)]);
        assert_eq!(doc.project().humanize, 0.3);
    }
}
