mod effects;
mod engine;
mod export;
mod history;
mod instruments;
mod mcp;
mod midi;
mod plugins;
mod project;
mod sequencer;
mod sounds;
mod storage;
mod templates;

use engine::Engine;
use history::Doc;
use project::{Command, Project, Sound, PATTERNS};
use sequencer::{Mode, Snapshot};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, RunEvent, State};

struct AppState {
    doc: Mutex<Doc>,
    /// `Err` holds a human-readable reason when no sound card could be opened.
    engine: Result<Engine, String>,
    /// Where the song is quietly kept between sessions. Set once at startup.
    autosave: OnceLock<PathBuf>,
    /// Address of the built-in MCP server for AI assistants, or why it is off.
    mcp: OnceLock<Result<String, String>>,
    /// The running app, for work that has to happen on the main thread. Unset in tests.
    handle: OnceLock<tauri::AppHandle>,
    main_thread: OnceLock<std::thread::ThreadId>,
    /// A song file the system asked the app to open (double-clicked, say),
    /// waiting for the window to pick it up.
    asked_to_open: Mutex<Option<PathBuf>>,
    /// What playing on a keyboard does right now.
    live: Mutex<Live>,
}

/// Where notes played live (on a MIDI keyboard or the computer's keys) go.
#[derive(Default)]
struct Live {
    /// The track the keys play. Without one, keys act as drum pads: the
    /// lowest C hits the first track, the next key the second, and so on.
    track: Option<u32>,
    /// The pattern on screen, which is where recorded notes are written.
    pattern: usize,
    /// Whether what is played while a pattern repeats is written into it.
    record: bool,
    held: Vec<Held>,
}

/// A key that is down.
struct Held {
    pitch: u8,
    /// The track slot it is sounding on.
    slot: usize,
    /// When recording a note: its track, pattern, start step, loudness and when it began.
    note: Option<(u32, usize, usize, f32, Instant)>,
}

/// Something played live that is to be written into a pattern.
enum Recorded {
    Hit { track: u32, pattern: usize, step: usize, kind: u8 },
    Note { track: u32, pattern: usize, pitch: u8, start: usize, length: usize, velocity: f32 },
}

/// How much time must pass between two dated copies, and how many are kept.
const BACKUP_EVERY: Duration = Duration::from_secs(5 * 60);
const BACKUPS_KEPT: usize = 24;

/// The lowest key of the drum pads (and of the piano roll).
const FIRST_PAD: u8 = 36;

impl AppState {
    fn doc(&self) -> MutexGuard<'_, Doc> {
        self.doc.lock().unwrap()
    }

    /// Sends the current song to the audio thread and returns a copy for the UI.
    fn publish(&self, doc: &Doc) -> Project {
        if let Ok(engine) = &self.engine {
            engine.set_snapshot(Box::new(Snapshot::from(doc.project())));
        }
        self.sync_plugins(doc.project());
        doc.project().clone()
    }

    fn on_main_thread(&self) -> bool {
        self.main_thread.get() == Some(&std::thread::current().id())
    }

    /// Loads and unloads plugins to match the song. Plugins must be handled
    /// on the main thread. When this is called from the main thread the work
    /// happens at once, while the caller may still hold the song's lock, so
    /// everything it needs from the song is gathered here and handed over.
    fn sync_plugins(&self, project: &Project) {
        let Some(handle) = self.handle.get() else { return };
        let wanted = plugins::slots(project);
        let bpm = project.bpm;
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            for problem in plugins::sync(&app.state::<AppState>(), wanted, bpm) {
                let _ = app.emit("plugin-problem", problem);
            }
        });
    }

    /// Runs `work` on the main thread, where plugins must be handled, and
    /// waits for its answer. Must not be called while holding the song's lock.
    fn on_main<R: Send + 'static>(&self, work: impl FnOnce(&AppState) -> R + Send + 'static) -> Result<R, String> {
        if self.on_main_thread() {
            return Ok(work(self));
        }
        let handle = self.handle.get().ok_or("The app is not running")?;
        let app = handle.clone();
        let (done, wait) = std::sync::mpsc::channel();
        handle
            .run_on_main_thread(move || {
                let _ = done.send(work(&app.state::<AppState>()));
            })
            .map_err(|e| e.to_string())?;
        wait.recv_timeout(Duration::from_secs(10)).map_err(|_| "The app did not respond in time".to_string())
    }

    /// A page of the settings of one of a track's plugins.
    fn plugin_settings(
        &self,
        track: u32,
        effect: bool,
        search: String,
        offset: usize,
        limit: usize,
    ) -> Result<plugins::Settings, String> {
        self.on_main(move |_| plugins::settings(track, effect, &search, offset, limit))?
    }

    /// Changes settings of one of a track's plugins.
    fn change_plugin_settings(
        &self,
        track: u32,
        effect: bool,
        changes: Vec<plugins::Change>,
    ) -> Result<Vec<plugins::Setting>, String> {
        self.on_main(move |app| plugins::change_settings(app, track, effect, &changes))?
    }

    /// Opens the own window of a track's effect plugin (`effect`) or of the
    /// instrument plugin that plays it, from any thread.
    fn open_plugin_window(&self, track: u32, effect: bool) -> Result<(), String> {
        if self.on_main_thread() {
            return plugins::open_window(track, effect);
        }
        let handle = self.handle.get().ok_or("The app is not running")?;
        let (done, wait) = std::sync::mpsc::channel();
        handle
            .run_on_main_thread(move || {
                let _ = done.send(plugins::open_window(track, effect));
            })
            .map_err(|e| e.to_string())?;
        wait.recv_timeout(Duration::from_secs(10)).map_err(|_| "The app did not respond in time".to_string())?
    }

    /// Copies every plugin's current settings into the song, so that saving
    /// or exporting includes them. Must not be called while holding the song's lock.
    fn capture_plugins(&self) {
        if self.on_main_thread() {
            return plugins::capture(self);
        }
        let Some(handle) = self.handle.get() else { return };
        let app = handle.clone();
        let (done, wait) = std::sync::mpsc::channel();
        let queued = handle.run_on_main_thread(move || {
            plugins::capture(&app.state::<AppState>());
            let _ = done.send(());
        });
        if queued.is_ok() {
            // If the main thread is tied up, carry on with the settings we already have.
            let _ = wait.recv_timeout(Duration::from_secs(3));
        }
    }

    /// A key went down or came up, on a MIDI keyboard or the computer's own.
    /// Plays it, and writes it into the pattern when recording.
    fn live_note(&self, pitch: u8, velocity: f32, down: bool, target: Option<u32>) {
        let Ok(engine) = &self.engine else { return };
        let mut live = self.live.lock().unwrap();
        if let Some(index) = live.held.iter().position(|h| h.pitch == pitch) {
            // Let go (also when a second "down" arrives for a key that is already down).
            let held = live.held.swap_remove(index);
            engine.live_off(held.slot, pitch);
            if let Some((track, pattern, start, velocity, since)) = held.note {
                let step_seconds = 60.0 / self.doc().project().bpm as f64 / 4.0;
                let length = ((since.elapsed().as_secs_f64() / step_seconds).round() as usize).max(1);
                self.record(Duration::ZERO, Recorded::Note { track, pattern, pitch, start, length, velocity });
            }
        }
        if !down {
            return;
        }

        let doc = self.doc();
        let project = doc.project();
        let slot = match target.or(live.track) {
            Some(id) => project.tracks.iter().position(|t| t.id == id),
            None => pitch.checked_sub(FIRST_PAD).map(usize::from).filter(|slot| *slot < project.tracks.len()),
        };
        let Some(slot) = slot else { return };
        let track = &project.tracks[slot];
        engine.live_on(slot, pitch, velocity);

        // Recording only makes sense while one pattern goes round and round.
        let mut note = None;
        if let (true, Some((step, -1))) = (live.record, engine.position()) {
            let pattern = live.pattern.min(PATTERNS - 1);
            let steps = project.pattern_steps(pattern);
            // Playing a touch early is normal, so aim for the nearest step.
            let progress = engine.step_progress();
            let early = progress > 0.5;
            let start = (step as usize + early as usize) % steps;
            // An early note is written only once its step has gone by, or it would sound twice.
            let step_seconds = 60.0 / project.bpm as f64 / 4.0;
            let wait = if early { Duration::from_secs_f64((1.0 - progress as f64) * step_seconds + 0.03) } else { Duration::ZERO };
            match &track.source {
                project::Source::Drum { .. } => {
                    let kind = if velocity > 0.9 { project::step::LOUD } else if velocity < 0.4 { project::step::SOFT } else { project::step::HIT };
                    self.record(wait, Recorded::Hit { track: track.id, pattern, step: start, kind });
                }
                project::Source::Synth { .. } if (project::MIN_PITCH..=project::MAX_PITCH).contains(&pitch) => {
                    note = Some((track.id, pattern, start, velocity, Instant::now()));
                }
                _ => {}
            }
        }
        live.held.push(Held { pitch, slot, note });
    }

    /// Writes recorded playing into the song after `wait`, off the caller's thread.
    fn record(&self, wait: Duration, what: Recorded) {
        static GESTURE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX / 2);
        let Some(handle) = self.handle.get().cloned() else { return };
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            let state = handle.state::<AppState>();
            let mut doc = state.doc();
            let done = match what {
                Recorded::Hit { track, pattern, step, kind } => {
                    doc.apply(Command::SetStepKind { track, pattern, step, kind }, None)
                }
                Recorded::Note { track, pattern, pitch, start, length, velocity } => {
                    let notes = |doc: &Doc| match doc.project().tracks.iter().find(|t| t.id == track).map(|t| &t.source) {
                        Some(project::Source::Synth { notes, .. }) => notes[pattern].clone(),
                        _ => Vec::new(),
                    };
                    // Going round again and playing the same note should not stack copies.
                    if notes(&doc).iter().any(|n| n.pitch == pitch && n.start == start) {
                        return;
                    }
                    // One undo step for the note and its loudness.
                    let gesture = Some(GESTURE.fetch_add(1, Ordering::Relaxed));
                    doc.apply(Command::AddNote { track, pattern, pitch, start, length }, gesture).and_then(|()| {
                        match notes(&doc).last() {
                            Some(note) => doc.apply(Command::SetVelocity { track, pattern, note: note.id, velocity }, gesture),
                            None => Ok(()),
                        }
                    })
                }
            };
            if done.is_ok() {
                let _ = handle.emit("project-changed", state.publish(&doc));
            }
        });
    }

    /// Where dated copies of the song are kept.
    fn backup_folder(&self) -> Option<PathBuf> {
        Some(self.autosave.get()?.parent()?.join("backups"))
    }

    /// Keeps a dated copy of the song as it is now, and throws out the oldest ones.
    fn back_up(&self) {
        let Some(folder) = self.backup_folder() else { return };
        let project = self.doc().project().clone();
        if let Err(e) = storage::back_up(&project, &folder, BACKUPS_KEPT) {
            eprintln!("backup failed: {e}");
        }
    }

    /// Writes the autosave file if the song changed since `saved`.
    /// Returns the revision that is now on disk.
    fn autosave(&self, saved: u64) -> u64 {
        let Some(path) = self.autosave.get() else { return saved };
        let (project, revision) = {
            let doc = self.doc();
            if doc.revision() == saved {
                return saved;
            }
            (doc.project().clone(), doc.revision())
        };
        match storage::save(&project, path) {
            Ok(()) => revision,
            Err(e) => {
                eprintln!("autosave failed: {e}");
                saved
            }
        }
    }
}

#[derive(Serialize)]
struct SoundInfo {
    id: Sound,
    label: &'static str,
    /// The family it belongs to, for grouping the list.
    group: &'static str,
}

/// Where playback is. `step` is -1 when stopped; `bar` is -1 unless the song is playing.
#[derive(Clone, Copy, Serialize)]
struct Playhead {
    step: i32,
    bar: i32,
}

/// How an AI assistant can connect: the server address, or why it is unavailable.
#[derive(Serialize)]
struct McpStatus {
    url: Option<String>,
    error: Option<String>,
}

#[tauri::command]
fn mcp_status(state: State<AppState>) -> McpStatus {
    match state.mcp.get() {
        Some(Ok(url)) => McpStatus { url: Some(url.clone()), error: None },
        Some(Err(e)) => McpStatus { url: None, error: Some(e.clone()) },
        None => McpStatus { url: None, error: Some("Still starting".into()) },
    }
}

#[tauri::command]
fn get_project(state: State<AppState>) -> Project {
    state.doc().project().clone()
}

#[tauri::command]
fn list_sounds() -> Vec<SoundInfo> {
    Sound::ALL.iter().map(|s| SoundInfo { id: *s, label: s.label(), group: s.group() }).collect()
}

#[tauri::command]
fn audio_error(state: State<AppState>) -> Option<String> {
    state.engine.as_ref().err().cloned()
}

/// The single entry point for changing the song. Commands sharing a
/// `gesture` id (one drag) are undone together.
#[tauri::command]
fn dispatch(command: Command, gesture: Option<u64>, state: State<AppState>) -> Result<Project, String> {
    let mut doc = state.doc();
    doc.apply(command, gesture)?;
    Ok(state.publish(&doc))
}

/// Steps back once. Returns nothing when there is nothing to undo.
#[tauri::command]
fn undo(state: State<AppState>) -> Option<Project> {
    let mut doc = state.doc();
    doc.undo().then(|| state.publish(&doc))
}

/// Steps forward once. Returns nothing when there is nothing to redo.
#[tauri::command]
fn redo(state: State<AppState>) -> Option<Project> {
    let mut doc = state.doc();
    doc.redo().then(|| state.publish(&doc))
}

/// The genre starter songs on offer.
#[tauri::command]
fn list_templates() -> Vec<templates::Template> {
    templates::TEMPLATES.to_vec()
}

/// Starts a new song: a genre starter if `template` names one, otherwise an
/// empty song with a basic set of instruments.
#[tauri::command]
fn new_project(template: Option<String>, state: State<AppState>) -> Result<Project, String> {
    let project = match template {
        Some(id) => templates::build(&id).ok_or_else(|| format!("There is no starter song called {id}"))?,
        None => Project::blank(),
    };
    let mut doc = state.doc();
    // Undo brings the previous song back.
    doc.replace_undoable(project);
    Ok(state.publish(&doc))
}

#[tauri::command]
fn open_project(path: PathBuf, state: State<AppState>) -> Result<Project, String> {
    let project = storage::load(&storage::locate(&path))?;
    let mut doc = state.doc();
    // Undo brings the previous song back.
    doc.replace_undoable(project);
    Ok(state.publish(&doc))
}

/// Installed instrument and effect plugins. Looking for them loads each one
/// briefly, so this runs off the main thread.
#[tauri::command]
async fn list_plugins() -> Result<Vec<plugins::PluginChoice>, String> {
    tauri::async_runtime::spawn_blocking(plugins::discover).await.map_err(|e| e.to_string())?
}

/// Opens the own window of a track's effect plugin, or of the instrument plugin that plays it.
#[tauri::command]
fn open_plugin_window(track: u32, effect: bool, state: State<AppState>) -> Result<(), String> {
    state.open_plugin_window(track, effect)
}

#[tauri::command]
fn save_project(path: PathBuf, state: State<AppState>) -> Result<(), String> {
    state.capture_plugins();
    let project = state.doc().project().clone();
    storage::save(&project, &path)
}

/// Starts playback: one pattern on repeat, or the song. The song can start
/// at `from_bar`, and with `until_bar` it keeps repeating the bars between.
#[tauri::command]
fn play(
    song: bool,
    pattern: usize,
    from_bar: Option<usize>,
    until_bar: Option<usize>,
    state: State<AppState>,
) -> Result<(), String> {
    if pattern >= PATTERNS {
        return Err(format!("Pattern {pattern} does not exist"));
    }
    let mode = if song { Mode::Song } else { Mode::Loop(pattern) };
    let from = from_bar.unwrap_or(0);
    let repeat = until_bar.map(|until| (from, until));
    state.engine.as_ref().map(|e| e.play(mode, from, repeat)).map_err(Clone::clone)
}

/// Switches which pattern repeats while playing. Does nothing in song mode.
#[tauri::command]
fn select_pattern(pattern: usize, state: State<AppState>) {
    if let Ok(engine) = &state.engine {
        engine.set_loop(pattern);
    }
}

#[tauri::command]
fn stop(state: State<AppState>) -> Result<(), String> {
    state.engine.as_ref().map(Engine::stop).map_err(Clone::clone)
}

#[tauri::command]
fn preview(sound: Sound, state: State<AppState>) {
    if let Ok(engine) = &state.engine {
        engine.trigger(sound.index(), 0.7);
    }
}

/// Plays one short note on a synth track, so clicking the piano makes sound.
#[tauri::command]
fn preview_note(track: u32, pitch: u8, state: State<AppState>) {
    let slot = state.doc().project().tracks.iter().position(|t| t.id == track);
    if let (Ok(engine), Some(slot)) = (&state.engine, slot) {
        engine.note(slot, pitch);
    }
}

/// How loud things are right now, for the meters on screen.
#[derive(Serialize)]
struct Levels {
    /// One per track, in the song's order, in decibels (-120 is silence).
    tracks: Vec<f32>,
    /// The loudest recent moment of the whole mix; 0 is the ceiling.
    peak: f32,
}

#[tauri::command]
fn levels(state: State<AppState>) -> Levels {
    match &state.engine {
        Ok(engine) => Levels { tracks: engine.levels_db(), peak: engine.peak_db() },
        Err(_) => Levels { tracks: Vec::new(), peak: -120.0 },
    }
}

/// The sampled instruments (real pianos, choirs and so on) found on this computer.
#[tauri::command]
async fn list_instruments() -> Vec<instruments::Instrument> {
    tauri::async_runtime::spawn_blocking(instruments::all).await.unwrap_or_default()
}

/// Has a sampled instrument play a synth track.
#[tauri::command]
fn use_instrument(
    track: u32,
    path: String,
    fade_in: Option<f32>,
    fade_out: Option<f32>,
    state: State<AppState>,
) -> Result<Project, String> {
    let tweaks = instruments::Tweaks { fade_in, fade_out };
    let slot = instruments::slot(&instruments::named(&path)?, tweaks)?;
    let mut doc = state.doc();
    doc.apply(Command::SetPlugin { track, plugin: Some(slot) }, None)?;
    Ok(state.publish(&doc))
}

/// The song file the system asked the app to open, if one is waiting. The
/// window asks at startup and whenever it hears "open-file", and opens it the
/// same way as a song picked by hand, so unsaved work is asked about first.
#[tauri::command]
fn take_opened_file(state: State<AppState>) -> Option<PathBuf> {
    state.asked_to_open.lock().unwrap().take()
}

/// The dated copies made while working, newest first.
#[tauri::command]
fn list_backups(state: State<AppState>) -> Vec<storage::Backup> {
    state.backup_folder().map(|folder| storage::backups(&folder)).unwrap_or_default()
}

/// Says where live playing goes: which track (none means drum pads), the
/// pattern on screen, and whether playing is recorded into it.
#[tauri::command]
fn set_live(track: Option<u32>, pattern: usize, record: bool, state: State<AppState>) {
    let mut live = state.live.lock().unwrap();
    live.track = track;
    live.pattern = pattern;
    live.record = record;
    // A tick on each beat helps to play in time while recording.
    if let Ok(engine) = &state.engine {
        engine.set_click(record);
    }
}

/// A key on the computer's keyboard went down or came up. With `track` it
/// plays that track whatever the keys are otherwise set to play.
#[tauri::command]
fn live_note(pitch: u8, velocity: f32, down: bool, track: Option<u32>, state: State<AppState>) {
    state.live_note(pitch.min(127), velocity.clamp(0.0, 1.0), down, track);
}

/// Names of the MIDI keyboards and pads that are plugged in.
#[tauri::command]
fn midi_devices() -> Vec<String> {
    midi::devices()
}

/// Writes the notes (not the sound) as a standard MIDI file.
#[tauri::command]
fn export_midi(path: PathBuf, song: bool, pattern: usize, loops: u32, state: State<AppState>) -> Result<(), String> {
    let what = if song { export::What::Song } else { export::What::Pattern { pattern, loops } };
    let bytes = midi::export(state.doc().project(), what)?;
    std::fs::write(&path, bytes).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

/// What came of opening a MIDI file: the new song, and remarks on what did not fit.
#[derive(Serialize)]
struct MidiImport {
    project: Project,
    remarks: Vec<String>,
}

/// Makes a new song out of a standard MIDI file.
#[tauri::command]
fn import_midi(path: PathBuf, state: State<AppState>) -> Result<MidiImport, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let midi::Imported { project, remarks } = midi::import(&bytes)?;
    let mut doc = state.doc();
    // Undo brings the previous song back.
    doc.replace_undoable(project);
    Ok(MidiImport { project: state.publish(&doc), remarks })
}

#[tauri::command]
async fn export_wav(
    path: PathBuf,
    song: bool,
    pattern: usize,
    loops: u32,
    normalise: Option<bool>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.capture_plugins();
    let project = state.doc().project().clone();
    let what = if song { export::What::Song } else { export::What::Pattern { pattern, loops } };
    let normalise = normalise.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || export::export_file(&project, &path, what, normalise))
        .await
        .map_err(|e| e.to_string())?
}

/// Writes one sound file per track into `folder`. Returns how many were written.
#[tauri::command]
async fn export_tracks(
    folder: PathBuf,
    song: bool,
    pattern: usize,
    loops: u32,
    format: String,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    state.capture_plugins();
    let project = state.doc().project().clone();
    let what = if song { export::What::Song } else { export::What::Pattern { pattern, loops } };
    let format = export::Format::of(std::path::Path::new(&format!("x.{format}")))?;
    tauri::async_runtime::spawn_blocking(move || export::export_stems(&project, &folder, what, format).map(|files| files.len()))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let project = Project::starter();
    let engine = Engine::start(Box::new(Snapshot::from(&project)));
    if let Err(e) = &engine {
        eprintln!("audio is unavailable: {e}");
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState { doc: Mutex::new(Doc::new(project)), engine, autosave: OnceLock::new(),
            mcp: OnceLock::new(),
            handle: OnceLock::new(),
            main_thread: OnceLock::new(),
            asked_to_open: Mutex::new(None),
            live: Mutex::new(Live::default()),
        })
        .setup(|app| {
            let state = app.state::<AppState>();
            let _ = state.handle.set(app.handle().clone());
            // Windows and Linux hand over a double-clicked song as an argument.
            if let Some(path) = std::env::args_os().skip(1).map(PathBuf::from).find(|p| storage::is_song(p)) {
                *state.asked_to_open.lock().unwrap() = Some(path);
            }
            let _ = state.main_thread.set(std::thread::current().id());
            // Plugins may only be loaded and released on this thread.
            let main = app.handle().clone();
            plugins::set_main_thread_runner(move |job| {
                let _ = main.run_on_main_thread(job);
            });

            // Pick up where the last session left off, if there was one.
            if let Ok(dir) = app.path().app_data_dir() {
                if std::fs::create_dir_all(&dir).is_ok() {
                    let path = dir.join("autosave").with_extension(storage::EXTENSION);
                    // Carry over the last session from before the file ending changed.
                    let old = path.with_extension(storage::OLD_EXTENSION);
                    if !path.exists() && old.exists() {
                        let _ = std::fs::rename(&old, &path);
                    }
                    if path.exists() {
                        match storage::load(&path) {
                            Ok(project) => {
                                let mut doc = state.doc();
                                doc.replace(project);
                                state.publish(&doc);
                            }
                            Err(e) => eprintln!("could not restore the last session: {e}"),
                        }
                    }
                    let _ = state.autosave.set(path);
                }
            }

            // Load the plugins the restored song uses, then look in on them a
            // few times a second (window upkeep, releasing unused ones).
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(150));
                let app = handle.clone();
                let _ = handle.run_on_main_thread(move || plugins::tick(&app.state::<AppState>()));
            });

            // Listen to MIDI keyboards and pads, including ones plugged in later.
            midi::init();
            let player = app.handle().clone();
            let announcer = app.handle().clone();
            midi::watch(
                move |pitch, velocity, down| player.state::<AppState>().live_note(pitch, velocity, down, None),
                move |names| {
                    let _ = announcer.emit("midi-devices", names);
                },
            );

            // Let AI assistants connect.
            let mcp = mcp::start(app.handle().clone());
            if let Err(e) = &mcp {
                eprintln!("the MCP server is off: {e}");
            }
            let _ = state.mcp.set(mcp);

            // Quietly save changes every couple of seconds.
            let handle = app.handle().clone();
            let mut saved = state.doc().revision();
            std::thread::spawn(move || {
                // Every few minutes of work also leaves a dated copy behind, to go back to.
                let mut backed_up = (saved, Instant::now());
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    let state = handle.state::<AppState>();
                    saved = state.autosave(saved);
                    if saved != backed_up.0 && backed_up.1.elapsed() >= BACKUP_EVERY {
                        state.back_up();
                        backed_up = (saved, Instant::now());
                    }
                }
            });

            // Tell the UI whenever the playhead moves to a new step.
            if let Ok(engine) = &state.engine {
                let playhead = engine.playhead();
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let mut last = -1;
                    loop {
                        std::thread::sleep(Duration::from_millis(8));
                        let now = playhead.load(Ordering::Relaxed);
                        if now != last {
                            last = now;
                            let position = if now < 0 {
                                Playhead { step: -1, bar: -1 }
                            } else {
                                Playhead { step: now & 0xff, bar: (now >> 8) - 1 }
                            };
                            let _ = handle.emit("playhead", position);
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_project,
            list_sounds,
            audio_error,
            mcp_status,
            dispatch,
            undo,
            redo,
            list_templates,
            new_project,
            open_project,
            save_project,
            list_plugins,
            open_plugin_window,
            play,
            select_pattern,
            stop,
            preview,
            preview_note,
            export_wav,
            export_tracks,
            set_live,
            live_note,
            midi_devices,
            export_midi,
            import_midi,
            list_backups,
            take_opened_file,
            list_instruments,
            use_instrument,
            levels
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|handle, event| match event {
        RunEvent::Exit => {
            // Keep the sounds dialled in on plugins, then close their windows.
            let state = handle.state::<AppState>();
            plugins::capture(&state);
            plugins::shut_down();
            // Catch anything changed since the last periodic autosave.
            // `u64::MAX` never matches a real revision, so this always writes.
            handle.state::<AppState>().autosave(u64::MAX);
        }
        // macOS hands over a double-clicked song this way, both when that
        // starts the app and while it is already running.
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            let song = urls.iter().filter_map(|url| url.to_file_path().ok()).find(|p| storage::is_song(p));
            if let Some(path) = song {
                *handle.state::<AppState>().asked_to_open.lock().unwrap() = Some(path);
                let _ = handle.emit("open-file", ());
            }
        }
        _ => {}
    });
}
