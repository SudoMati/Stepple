//! Instrument plugins (VST3) installed on the computer.
//!
//! A plugin can play a synth track's notes instead of the built-in synth.
//! This module finds installed plugins, loads them, feeds them notes from
//! the sequencer, opens their own windows, and keeps their settings with
//! the song.
//!
//! Threads: a plugin is created, shown and released on the main thread (the
//! [`Rack`]), and makes sound on the audio thread (a [`Voice`]). The two
//! share it through a mutex. The audio thread never waits for that mutex: if
//! the main thread is busy with the plugin, that block of the track is silent.

use crate::project::{PluginSlot, Project, Source};
use crate::sequencer::{External, ExternalEffect, BLOCK};
use crate::AppState;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use vst3_host::audio::AudioBuffers;
use vst3_host::midi::{MidiChannel, MidiEvent};
use vst3_host::{Plugin, PluginWindow, Vst3Host};

type Shared = Arc<Mutex<Plugin>>;

/// Which plugin of a track is meant: `(track id, is it the effect?)`. A
/// track can have an instrument plugin playing its notes and an effect
/// plugin its sound passes through.
pub type Key = (u32, bool);

/// A poisoned lock only means some other thread panicked while holding it;
/// the plugin itself is still there, so carry on.
fn lock(plugin: &Shared) -> MutexGuard<'_, Plugin> {
    plugin.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn host(sample_rate: f32) -> Result<Vst3Host, String> {
    Vst3Host::builder()
        .sample_rate(sample_rate as f64)
        .block_size(BLOCK)
        .scan_default_paths()
        .build()
        .map_err(|e| format!("Plugin support could not start: {e}"))
}

// ---------------------------------------------------------------------------
// Finding plugins
// ---------------------------------------------------------------------------

/// An installed plugin, as offered in the app.
#[derive(Debug, Clone, Serialize)]
pub struct PluginChoice {
    pub path: String,
    pub name: String,
    pub vendor: String,
    /// Whether it is an instrument (plays notes) rather than an effect.
    pub instrument: bool,
    /// Whether it has a window of its own.
    pub has_window: bool,
}

type Job = Box<dyn FnOnce() + Send + 'static>;

/// How to run a job on the app's main thread. Unset in tests and tools.
static MAIN_THREAD: std::sync::OnceLock<Box<dyn Fn(Job) + Send + Sync>> = std::sync::OnceLock::new();

/// Tells this module how to get work onto the app's main thread.
pub fn set_main_thread_runner(runner: impl Fn(Job) + Send + Sync + 'static) {
    let _ = MAIN_THREAD.set(Box::new(runner));
}

/// Runs `work` where plugins may be loaded and released, and waits for it.
///
/// Many plugins build parts of their window as soon as they load, and that
/// is only safe on the app's main thread: doing it elsewhere corrupts memory
/// and crashes. So inside the app every load goes through here. Without an
/// app (tests), the calling thread is used. Returns `None` if the main
/// thread does not get to it within two minutes.
fn on_plugin_thread<R: Send + 'static>(work: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    let Some(run) = MAIN_THREAD.get() else { return Some(work()) };
    let (done, wait) = std::sync::mpsc::channel();
    run(Box::new(move || {
        let _ = done.send(work());
    }));
    wait.recv_timeout(std::time::Duration::from_secs(120)).ok()
}

/// The installed plugins, remembered together with what the plugin folders
/// held at the time, so newly installed plugins are noticed.
static FOUND: Mutex<Option<(Vec<String>, Vec<PluginChoice>)>> = Mutex::new(None);

/// The names of everything in the usual VST3 folders.
fn installed() -> Vec<String> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let mut folders = vec![
        std::path::PathBuf::from("/Library/Audio/Plug-Ins/VST3"),
        home.join("Library/Audio/Plug-Ins/VST3"),
        home.join(".vst3"),
        std::path::PathBuf::from("/usr/lib/vst3"),
        std::path::PathBuf::from("/usr/local/lib/vst3"),
    ];
    if let Some(common) = std::env::var_os("CommonProgramFiles") {
        folders.push(std::path::PathBuf::from(common).join("VST3"));
    }
    let mut names: Vec<String> = folders
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten().map(|e| e.path().to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names
}

/// The installed plugins. The first call looks through the standard plugin
/// folders, which loads each plugin briefly to ask what it is; later calls
/// reuse that answer until something is installed or removed.
pub fn discover() -> Result<Vec<PluginChoice>, String> {
    let now = installed();
    if let Some((then, found)) = FOUND.lock().unwrap_or_else(|p| p.into_inner()).clone() {
        if then == now {
            return Ok(found);
        }
    }
    let found = on_plugin_thread(scan).ok_or("The app was too busy to look for plugins")??;
    *FOUND.lock().unwrap_or_else(|p| p.into_inner()) = Some((now, found.clone()));
    Ok(found)
}

fn scan() -> Result<Vec<PluginChoice>, String> {
    let found = host(44_100.0)?.discover_plugins().map_err(|e| format!("Could not look for plugins: {e}"))?;
    let mut choices: Vec<PluginChoice> = found
        .into_iter()
        .map(|p| PluginChoice {
            path: p.path.to_string_lossy().into_owned(),
            instrument: p.has_midi_input && p.audio_outputs > 0 && !p.category.starts_with("Fx"),
            has_window: p.has_gui,
            name: p.name,
            vendor: p.vendor,
        })
        .collect();
    choices.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(choices)
}

// ---------------------------------------------------------------------------
// Loading and making sound
// ---------------------------------------------------------------------------

/// Loads the plugin for a track and restores its saved settings, if any.
fn load(host: &mut Vst3Host, slot: &PluginSlot) -> Result<Shared, String> {
    let missing = || format!("The plugin {} is not installed on this computer ({})", slot.name, slot.path);
    if !std::path::Path::new(&slot.path).exists() {
        return Err(missing());
    }
    let mut plugin = host.load_plugin(&slot.path).map_err(|e| format!("{} could not be loaded: {e}", slot.name))?;
    if !slot.state.is_empty() {
        // A sound that will not restore is not a reason to refuse the plugin:
        // it then simply starts with its default sound.
        match BASE64.decode(&slot.state) {
            Ok(state) => {
                if let Err(e) = plugin.load_state(&state) {
                    eprintln!("{}: saved settings could not be restored: {e}", slot.name);
                }
            }
            Err(e) => eprintln!("{}: saved settings are unreadable: {e}", slot.name),
        }
    }
    plugin.start_processing().map_err(|e| format!("{} could not start: {e}", slot.name))?;
    Ok(Arc::new(Mutex::new(plugin)))
}

/// Plugins that stay silent until their window has been built. Decent Sampler
/// reads an instrument's sound files in the background (about a second), and
/// only starts using them when its window is built after that. Building the
/// window earlier does nothing, and there is no way to ask whether it is
/// ready, so such a plugin is "woken" a few times in its first seconds.
const NEEDS_WAKING: [&str; 1] = ["DecentSampler"];

/// When to wake a freshly loaded plugin, in seconds after loading.
const WAKE_AFTER: [f32; 5] = [0.6, 1.3, 2.5, 5.0, 10.0];

/// How many of those wake-ups an export waits for before it starts. The live
/// audio thread stays away from the plugin for just as long (see [`Settled`]).
const EXPORT_WAKES: usize = 3;

/// Whether the audio thread may use a plugin yet. A sampler that is still
/// reading its sound files rearranges itself on the main thread on its own
/// schedule, outside the plugin's lock. Decent Sampler has crashed the app
/// when it was asked for sound in the middle of that, so until such a plugin
/// has had its first wake-ups it is left alone and its track is silent.
type Settled = Arc<AtomicBool>;

fn settled(name: &str) -> Settled {
    Arc::new(AtomicBool::new(!NEEDS_WAKING.contains(&name)))
}

/// Builds the plugin's window where nobody can see it and takes it away
/// again at once, for the plugins that need that before they make sound.
#[cfg(target_os = "macos")]
fn wake(plugin: &mut Plugin) {
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::NSView;
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    // Views may only be made on the main thread (which is where plugins are loaded in the app).
    let Some(main) = MainThreadMarker::new() else { return };
    if !NEEDS_WAKING.contains(&plugin.info().name.as_str()) || !plugin.has_editor() {
        return;
    }
    let (width, height) = plugin.get_editor_size().unwrap_or((800, 600));
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width as f64, height as f64));
    // A view that is in no window at all.
    let view = NSView::initWithFrame(NSView::alloc(main), frame);
    // SAFETY: `view` is a live view that outlives the editor, which is closed again before it is dropped.
    let handle = unsafe { vst3_host::WindowHandle::from_nsview(Retained::as_ptr(&view) as *mut std::ffi::c_void) };
    if plugin.open_editor(handle).is_ok() {
        let _ = plugin.close_editor();
    }
}

/// Not worked out for other systems yet: there the plugin's window has to be opened by hand once.
#[cfg(not(target_os = "macos"))]
fn wake(_plugin: &mut Plugin) {}

#[derive(Clone, Copy)]
struct Pending {
    on: bool,
    pitch: u8,
    velocity: u8,
    offset: usize,
}

/// The audio thread's end of a plugin: collects the notes for the coming
/// block, then has the plugin play that block.
pub struct Voice {
    plugin: Shared,
    settled: Settled,
    buffers: AudioBuffers,
    pending: Vec<Pending>,
}

impl Voice {
    fn new(plugin: Shared, settled: Settled, sample_rate: f32) -> Self {
        Voice {
            plugin,
            settled,
            buffers: AudioBuffers::new(0, 2, BLOCK, sample_rate as f64),
            // Room is set aside up front so the audio thread never has to ask for memory.
            pending: Vec::with_capacity(256),
        }
    }

    fn queue(&mut self, note: Pending) {
        if self.pending.len() < self.pending.capacity() {
            self.pending.push(note);
        }
    }
}

impl External for Voice {
    fn note_on(&mut self, pitch: u8, velocity: f32, offset: usize) {
        let velocity = (velocity.clamp(0.0, 1.0) * 127.0).round().max(1.0) as u8;
        self.queue(Pending { on: true, pitch, velocity, offset });
    }

    fn note_off(&mut self, pitch: u8, offset: usize) {
        self.queue(Pending { on: false, pitch, velocity: 0, offset });
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(BLOCK);
        left.fill(0.0);
        right.fill(0.0);
        if !self.settled.load(Ordering::Relaxed) {
            // Notes from before it was ready are not played late.
            self.pending.clear();
            return;
        }
        // Never wait: if the main thread is busy with the plugin (opening its
        // window, saving its settings), skip this block and keep the notes for the next.
        let Ok(mut plugin) = self.plugin.try_lock() else {
            for note in &mut self.pending {
                note.offset = 0;
            }
            return;
        };
        for note in self.pending.drain(..) {
            let channel = MidiChannel::Ch1;
            let event = if note.on {
                MidiEvent::NoteOn { channel, note: note.pitch, velocity: note.velocity }
            } else {
                MidiEvent::NoteOff { channel, note: note.pitch, velocity: 0 }
            };
            let _ = plugin.send_midi_event_at(event, note.offset.min(frames.saturating_sub(1)) as i32);
        }
        // The length of the buffers tells the plugin how many frames to make.
        // They were created at full size, so changing the length here never allocates.
        for channel in &mut self.buffers.outputs {
            channel.resize(frames, 0.0);
        }
        if plugin.process_audio(&mut self.buffers).is_err() {
            return;
        }
        let outputs = &self.buffers.outputs;
        match outputs.len() {
            0 => {}
            1 => {
                left[..frames].copy_from_slice(&outputs[0][..frames]);
                right[..frames].copy_from_slice(&outputs[0][..frames]);
            }
            _ => {
                left[..frames].copy_from_slice(&outputs[0][..frames]);
                right[..frames].copy_from_slice(&outputs[1][..frames]);
            }
        }
        // A plugin that misbehaves must not be able to wreck the whole mix.
        for sample in left.iter_mut().chain(right.iter_mut()) {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
    }
}

/// The audio thread's end of an effect plugin: hands it a block of a
/// track's sound and takes back what it made of it.
pub struct EffectVoice {
    plugin: Shared,
    settled: Settled,
    buffers: AudioBuffers,
}

impl EffectVoice {
    fn new(plugin: Shared, settled: Settled, sample_rate: f32) -> Self {
        EffectVoice { plugin, settled, buffers: AudioBuffers::new(2, 2, BLOCK, sample_rate as f64) }
    }
}

impl ExternalEffect for EffectVoice {
    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(BLOCK);
        if !self.settled.load(Ordering::Relaxed) {
            return;
        }
        // Never wait: if the main thread is busy with the plugin, this block
        // of the track simply goes through unchanged.
        let Ok(mut plugin) = self.plugin.try_lock() else { return };
        let buffers = &mut self.buffers;
        if buffers.inputs.len() < 2 || buffers.outputs.len() < 2 {
            return;
        }
        // Created at full size, so changing the length never allocates.
        for channel in buffers.inputs.iter_mut().chain(buffers.outputs.iter_mut()) {
            channel.resize(frames, 0.0);
        }
        buffers.inputs[0].copy_from_slice(&left[..frames]);
        buffers.inputs[1].copy_from_slice(&right[..frames]);
        if plugin.process_audio(buffers).is_err() {
            return;
        }
        // A plugin that misbehaves must not be able to wreck the whole mix.
        let sane = |channel: &[f32]| channel.iter().all(|s| s.is_finite());
        if sane(&buffers.outputs[0]) && sane(&buffers.outputs[1]) {
            left[..frames].copy_from_slice(&buffers.outputs[0]);
            right[..frames].copy_from_slice(&buffers.outputs[1]);
        }
    }
}

/// Every plugin a project uses: the instruments that play synth tracks and
/// the effects that tracks pass through.
pub fn slots(project: &Project) -> Vec<(Key, PluginSlot)> {
    let mut found = Vec::new();
    for t in &project.tracks {
        if let Source::Synth { plugin: Some(slot), .. } = &t.source {
            found.push(((t.id, false), slot.clone()));
        }
        if let Some(slot) = &t.effect {
            found.push(((t.id, true), slot.clone()));
        }
    }
    found
}

thread_local! {
    /// The plugins behind each [`Offline`] in progress, kept on the thread
    /// that loaded them so they are also released there.
    static OFFLINE: RefCell<HashMap<u64, (Vec<Shared>, Vst3Host)>> = RefCell::new(HashMap::new());
}

static NEXT_OFFLINE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Plugins loaded just for rendering a file.
///
/// The plugins are loaded and released on the plugin thread (see
/// [`on_plugin_thread`]); the `instruments` and `effects` handed out here
/// only make sound, which is safe on any thread. Whoever takes them must
/// drop them before this value, so that the plugins' last references are
/// the ones on the plugin thread.
pub struct Offline {
    pub instruments: Vec<(u32, Box<dyn External>)>,
    pub effects: Vec<(u32, Box<dyn ExternalEffect>)>,
    pub problems: Vec<String>,
    /// Names the loaded plugins in [`OFFLINE`], if any were loaded.
    token: Option<u64>,
}

impl Offline {
    pub fn new(project: &Project, sample_rate: f32) -> Offline {
        let wanted = slots(project);
        let bpm = project.bpm;
        let slow_starters = wanted.iter().any(|(_, slot)| NEEDS_WAKING.contains(&slot.name.as_str()));
        let empty = || Offline { instruments: Vec::new(), effects: Vec::new(), problems: Vec::new(), token: None };
        if wanted.is_empty() {
            return empty();
        }
        let offline = on_plugin_thread(move || Self::load_all(wanted, sample_rate, bpm)).unwrap_or_else(|| {
            let mut offline = empty();
            offline.problems.push("The app was too busy to load the song's plugins".into());
            offline
        });
        if let (true, Some(token)) = (slow_starters, offline.token) {
            // A sampler plays nothing until its sound files are read and it has
            // been woken. An export would otherwise be over before it began.
            let mut waited = 0.0;
            for at in &WAKE_AFTER[..EXPORT_WAKES] {
                std::thread::sleep(std::time::Duration::from_secs_f32(at - waited));
                waited = *at;
                on_plugin_thread(move || {
                    OFFLINE.with_borrow(|all| {
                        for plugin in all.get(&token).map(|(plugins, _)| plugins.as_slice()).unwrap_or_default() {
                            wake(&mut lock(plugin));
                        }
                    })
                });
            }
        }
        offline
    }

    /// Runs on the plugin thread.
    fn load_all(wanted: Vec<(Key, PluginSlot)>, sample_rate: f32, bpm: f32) -> Offline {
        let mut offline = Offline { instruments: Vec::new(), effects: Vec::new(), problems: Vec::new(), token: None };
        let mut host = match host(sample_rate) {
            Ok(host) => host,
            Err(e) => {
                offline.problems.push(e);
                return offline;
            }
        };
        let mut keep = Vec::new();
        for ((id, is_effect), slot) in wanted {
            match load(&mut host, &slot) {
                Ok(plugin) => {
                    let _ = lock(&plugin).set_tempo(bpm as f64);
                    keep.push(plugin.clone());
                    // An export only starts playing after its own wait (see `new`).
                    let ready = Arc::new(AtomicBool::new(true));
                    if is_effect {
                        offline.effects.push((id, Box::new(EffectVoice::new(plugin, ready, sample_rate))));
                    } else {
                        offline.instruments.push((id, Box::new(Voice::new(plugin, ready, sample_rate))));
                    }
                }
                Err(e) => offline.problems.push(e),
            }
        }
        let token = NEXT_OFFLINE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        OFFLINE.with_borrow_mut(|all| all.insert(token, (keep, host)));
        offline.token = Some(token);
        offline
    }
}

impl Drop for Offline {
    fn drop(&mut self) {
        // Anything not handed out goes first, then the plugins themselves, on their own thread.
        self.instruments.clear();
        self.effects.clear();
        if let Some(token) = self.token.take() {
            on_plugin_thread(move || OFFLINE.with_borrow_mut(|all| drop(all.remove(&token))));
        }
    }
}

// ---------------------------------------------------------------------------
// The live plugins (main thread only)
// ---------------------------------------------------------------------------

struct Loaded {
    plugin: Shared,
    path: String,
    name: String,
    window: Option<PluginWindow>,
    settled: Settled,
    /// When it was loaded, and how many of its wake-ups it has had (see [`NEEDS_WAKING`]).
    since: std::time::Instant,
    wakes: usize,
    /// The settings the plugin is known to have: what it was loaded with, or
    /// what it last reported. A song that asks for anything else has been
    /// edited (another instrument chosen, an undo), so the plugin is given those.
    state: String,
    /// The song speed the plugin was last told about.
    bpm: f32,
}

/// The plugins in use by the open song.
#[derive(Default)]
struct Rack {
    host: Option<Vst3Host>,
    loaded: HashMap<Key, Loaded>,
    /// Plugins no longer in use, kept until the audio thread has let go of
    /// them so that they are always released here, on the main thread.
    retired: Vec<Shared>,
    /// Track and plugin path of loads that failed, so they are reported once
    /// rather than retried on every edit.
    failed: HashSet<(Key, String)>,
}

thread_local! {
    static RACK: RefCell<Rack> = RefCell::new(Rack::default());
}

/// Brings the loaded plugins in line with the open song: loads the ones it
/// now needs and lets go of the ones it no longer uses. Returns messages for
/// the user about plugins that could not be loaded. Main thread only.
///
/// `wanted` is the song's plugin tracks (see [`slots`]). It is passed in
/// rather than read here because this can run while the caller still holds
/// the song's lock, and must therefore never take that lock itself.
pub fn sync(app: &AppState, wanted: Vec<(Key, PluginSlot)>, bpm: f32) -> Vec<String> {
    let Ok(engine) = &app.engine else { return Vec::new() };
    let mut problems = Vec::new();
    RACK.with_borrow_mut(|rack| {
        // Let go of plugins whose track is gone or now uses a different plugin.
        let stale: Vec<Key> = rack
            .loaded
            .iter()
            .filter(|(id, loaded)| !wanted.iter().any(|(wanted_id, slot)| wanted_id == *id && slot.path == loaded.path))
            .map(|(id, _)| *id)
            .collect();
        for key in stale {
            let (id, is_effect) = key;
            eprintln!("plugins: track {id} no longer uses its {}", if is_effect { "effect plugin" } else { "plugin" });
            if is_effect {
                engine.set_effect(id, None);
            } else {
                engine.set_external(id, None);
            }
            if let Some(mut loaded) = rack.loaded.remove(&key) {
                if let Some(mut window) = loaded.window.take() {
                    window.close();
                }
                rack.retired.push(loaded.plugin);
            }
        }
        rack.failed.retain(|(id, path)| wanted.iter().any(|(w, slot)| w == id && &slot.path == path));

        for (key, slot) in wanted {
            let (id, is_effect) = key;
            if let Some(loaded) = rack.loaded.get_mut(&key) {
                if loaded.bpm != bpm {
                    // So the plugin's own echoes, arpeggios and wobbles follow the song's speed.
                    let _ = lock(&loaded.plugin).set_tempo(bpm as f64);
                    loaded.bpm = bpm;
                }
                if !slot.state.is_empty() && slot.state != loaded.state {
                    if let Ok(state) = BASE64.decode(&slot.state) {
                        if let Err(e) = lock(&loaded.plugin).load_state(&state) {
                            problems.push(format!("{} could not take its new settings: {e}", loaded.name));
                        }
                    }
                    loaded.state = slot.state;
                    // Like a fresh load, it may need waking before it sounds.
                    loaded.since = std::time::Instant::now();
                    loaded.wakes = 0;
                    loaded.settled.store(!NEEDS_WAKING.contains(&loaded.name.as_str()), Ordering::Relaxed);
                }
                continue;
            }
            if rack.failed.contains(&(key, slot.path.clone())) {
                continue;
            }
            if rack.host.is_none() {
                match host(engine.sample_rate()) {
                    Ok(host) => rack.host = Some(host),
                    Err(e) => {
                        problems.push(e);
                        return;
                    }
                }
            }
            match load(rack.host.as_mut().unwrap(), &slot) {
                Ok(plugin) => {
                    let _ = lock(&plugin).set_tempo(bpm as f64);
                    let rate = engine.sample_rate();
                    let settled = settled(&slot.name);
                    if is_effect {
                        eprintln!("plugins: {} now works on track {id}", slot.name);
                        engine.set_effect(id, Some(Box::new(EffectVoice::new(plugin.clone(), settled.clone(), rate))));
                    } else {
                        eprintln!("plugins: {} is now playing track {id}", slot.name);
                        engine.set_external(id, Some(Box::new(Voice::new(plugin.clone(), settled.clone(), rate))));
                    }
                    rack.loaded.insert(key, Loaded { plugin, path: slot.path, name: slot.name, window: None, settled, since: std::time::Instant::now(), wakes: 0, state: slot.state, bpm });
                }
                Err(e) => {
                    rack.failed.insert((key, slot.path));
                    problems.push(e);
                }
            }
        }
    });
    problems
}

/// Asks every loaded plugin for its current settings and stores them in the
/// song, so they are saved and exported with it. Main thread only.
pub fn capture(app: &AppState) {
    let states: Vec<(Key, String)> = RACK.with_borrow_mut(|rack| {
        rack.loaded
            .iter_mut()
            .filter_map(|(id, loaded)| {
                let state = BASE64.encode(lock(&loaded.plugin).save_state().ok()?);
                loaded.state = state.clone();
                Some((*id, state))
            })
            .collect()
    });
    let mut doc = app.doc();
    for ((id, is_effect), state) in states {
        doc.set_plugin_state(id, is_effect, state);
    }
}

/// Opens the own window of one of a track's plugins: its effect plugin, or
/// the instrument plugin that plays it. Main thread only.
pub fn open_window(track: u32, effect: bool) -> Result<(), String> {
    RACK.with_borrow_mut(|rack| {
        let loaded = rack.loaded.get_mut(&(track, effect)).ok_or("That track's plugin is not loaded")?;
        if loaded.window.as_ref().is_some_and(|w| w.is_open()) {
            return Ok(()); // already showing
        }
        if !lock(&loaded.plugin).has_editor() {
            return Err(format!("{} has no window of its own", loaded.name));
        }
        if let Some(mut old) = loaded.window.take() {
            old.close();
        }
        let mut window = PluginWindow::new(loaded.plugin.clone());
        window.open().map_err(|e| format!("The window of {} could not be opened: {e}", loaded.name))?;
        eprintln!("plugins: opened the window of {} (track {track})", loaded.name);
        loaded.window = Some(window);
        Ok(())
    })
}

/// Housekeeping, a few times a second: keeps plugin windows responsive,
/// notices ones the user closed (and keeps the settings they made there),
/// and releases plugins the audio thread has finished with. Main thread only.
pub fn tick(app: &AppState) {
    if let Ok(engine) = &app.engine {
        engine.collect();
    }
    let mut closed = Vec::new();
    RACK.with(|rack| {
        // A plugin opening its window can let other main-thread work run in
        // the middle of it. If the rack is in use right now, come back next time.
        let Ok(mut rack) = rack.try_borrow_mut() else { return };
        let rack = &mut *rack;
        for (id, loaded) in rack.loaded.iter_mut() {
            if loaded.wakes < WAKE_AFTER.len() && loaded.since.elapsed().as_secs_f32() >= WAKE_AFTER[loaded.wakes] {
                loaded.wakes += 1;
                // With its real window open the plugin is awake already (and has only the one window).
                if loaded.window.is_none() {
                    wake(&mut lock(&loaded.plugin));
                }
                if loaded.wakes >= EXPORT_WAKES {
                    loaded.settled.store(true, Ordering::Relaxed);
                }
            }
            let Some(window) = loaded.window.as_mut() else { continue };
            let _ = window.service_platform_events();
            if window.closed_by_user() {
                window.close();
                loaded.window = None;
                if let Ok(state) = lock(&loaded.plugin).save_state() {
                    loaded.state = BASE64.encode(state);
                    closed.push((*id, loaded.state.clone()));
                }
            }
        }
        rack.retired.retain(|plugin| Arc::strong_count(plugin) > 1);
    });
    if !closed.is_empty() {
        let mut doc = app.doc();
        for ((id, is_effect), state) in closed {
            doc.set_plugin_state(id, is_effect, state);
        }
    }
}

// ---------------------------------------------------------------------------
// A plugin's own settings
// ---------------------------------------------------------------------------

/// One of a plugin's own settings (what plugin makers call a parameter).
#[derive(Debug, Clone, Serialize)]
pub struct Setting {
    pub id: u32,
    pub name: String,
    /// Where it stands between its lowest (0) and highest (1) position.
    pub value: f64,
    /// The same value the way the plugin itself displays it, such as "250.00 ms".
    pub shown: String,
    /// For settings that are a choice between a few things: every choice, in order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
}

/// A page of a plugin's settings.
#[derive(Debug, Serialize)]
pub struct Settings {
    pub plugin: String,
    /// How many settings matched the search, and how many the plugin has in all.
    pub matching: usize,
    pub total: usize,
    pub offset: usize,
    pub settings: Vec<Setting>,
}

/// A requested change to one setting: which one (by `id` or by exact
/// `name`) and what to (a `value` from 0 to 1, or one of its `option`s by name).
#[derive(Debug, Clone, Deserialize)]
pub struct Change {
    pub id: Option<u32>,
    pub name: Option<String>,
    pub value: Option<f64>,
    pub option: Option<String>,
}

/// Choices are only spelled out for settings with at most this many of them.
const MAX_OPTIONS: i32 = 60;

fn tidy(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

/// Whether a displayed value reads as a name ("Reverb 1", "Off") rather than a number ("250.00 ms").
fn is_a_name(shown: &str) -> bool {
    shown.trim().chars().next().is_some_and(|c| c.is_alphabetic())
}

/// Every choice of a setting that is a choice between a few things, each
/// with the value (0 to 1) that selects it.
///
/// Plugins are supposed to say how many choices a setting has, but some
/// (Surge XT among them) present a list as a smooth knob. For those, the
/// knob is swept from end to end and the names the plugin shows are collected.
fn options(plugin: &Plugin, parameter: &vst3_host::Parameter) -> Option<Vec<(String, f64)>> {
    let show = |value: f64| plugin.format_parameter(parameter.id, value).unwrap_or_default();
    let steps = parameter.step_count;
    if (1..=MAX_OPTIONS).contains(&steps) {
        return Some((0..=steps).map(|step| step as f64 / steps as f64).map(|v| (show(v), v)).collect());
    }
    if steps != 0 || !is_a_name(&show(parameter.value)) {
        return None;
    }
    const POINTS: usize = 600;
    // For each name: the first and last point of the sweep that showed it.
    let mut found: Vec<(String, usize, usize)> = Vec::new();
    for point in 0..=POINTS {
        let name = show(point as f64 / POINTS as f64);
        match found.last_mut() {
            Some((last, _, end)) if *last == name => *end = point,
            _ => found.push((name, point, point)),
        }
        if found.len() > MAX_OPTIONS as usize {
            return None; // not a short list after all
        }
    }
    // The middle of each stretch selects that choice most safely.
    (found.len() >= 2).then(|| found.into_iter().map(|(name, a, b)| (name, (a + b) as f64 / 2.0 / POINTS as f64)).collect())
}

fn describe(plugin: &Plugin, parameter: &vst3_host::Parameter, value: f64, with_options: bool) -> Setting {
    Setting {
        id: parameter.id,
        name: parameter.name.clone(),
        value: tidy(value),
        shown: plugin.format_parameter(parameter.id, value).unwrap_or_default(),
        options: with_options
            .then(|| options(plugin, parameter))
            .flatten()
            .map(|choices| choices.into_iter().map(|(name, _)| name).collect()),
    }
}

/// The settings a plugin lets a host change (read-only ones are left out).
fn changeable(plugin: &Plugin) -> Result<Vec<vst3_host::Parameter>, String> {
    let all = plugin.get_parameters().map_err(|e| format!("The plugin's settings could not be read: {e}"))?;
    Ok(all.into_iter().filter(|p| !p.is_read_only).collect())
}

/// Lists a plugin's settings whose name contains every word of `search`
/// (any case; an empty search matches all), `limit` at a time from `offset`.
pub fn list_settings(plugin: &Plugin, search: &str, offset: usize, limit: usize) -> Result<Settings, String> {
    let all = changeable(plugin)?;
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    let matching: Vec<&vst3_host::Parameter> = all
        .iter()
        .filter(|p| {
            let name = p.name.to_lowercase();
            words.iter().all(|word| name.contains(word))
        })
        .collect();
    let page: Vec<&vst3_host::Parameter> = matching.iter().skip(offset).take(limit.clamp(1, 100)).copied().collect();
    // Spelling out choices costs words, so only do it when a few settings are shown.
    let with_options = page.len() <= 15;
    Ok(Settings {
        plugin: plugin.info().name.clone(),
        matching: matching.len(),
        total: all.len(),
        offset,
        settings: page.iter().map(|p| describe(plugin, p, p.value, with_options)).collect(),
    })
}

/// Applies changes to a plugin's settings. Every change is checked first;
/// if any of them is wrong, none is made. Returns the settings as they are afterwards.
pub fn apply_changes(plugin: &mut Plugin, changes: &[Change]) -> Result<Vec<Setting>, String> {
    if changes.is_empty() || changes.len() > 200 {
        return Err("Send between 1 and 200 changes".into());
    }
    let all = changeable(plugin)?;
    let mut resolved = Vec::new();
    for (index, change) in changes.iter().enumerate() {
        let wrong = |why: String| format!("Change {} is wrong, so nothing was changed: {why}", index + 1);
        let parameter = match (&change.id, &change.name) {
            (Some(id), _) => all.iter().find(|p| p.id == *id).ok_or_else(|| wrong(format!("there is no setting with id {id}")))?,
            (None, Some(name)) => {
                let found: Vec<_> = all.iter().filter(|p| p.name.eq_ignore_ascii_case(name)).collect();
                match found.len() {
                    1 => found[0],
                    0 => return Err(wrong(format!("there is no setting called \"{name}\"; search for it first"))),
                    _ => return Err(wrong(format!("several settings are called \"{name}\"; use the id instead"))),
                }
            }
            (None, None) => return Err(wrong("say which setting, with `id` or `name`".into())),
        };
        let value = match (&change.value, &change.option) {
            (Some(value), None) if value.is_finite() => value.clamp(0.0, 1.0),
            (None, Some(wanted)) => {
                let choices = options(plugin, parameter)
                    .ok_or_else(|| wrong(format!("\"{}\" is not a choice between options; give a `value` from 0 to 1", parameter.name)))?;
                let exact = choices.iter().find(|(name, _)| name.eq_ignore_ascii_case(wanted));
                let close = || choices.iter().find(|(name, _)| name.to_lowercase().contains(&wanted.to_lowercase()));
                let (_, value) = exact.or_else(close).ok_or_else(|| {
                    let names: Vec<&str> = choices.iter().map(|(name, _)| name.as_str()).collect();
                    wrong(format!("\"{}\" has no option \"{wanted}\". Its options: {}", parameter.name, names.join(", ")))
                })?;
                *value
            }
            _ => return Err(wrong("give either `value` (a number from 0 to 1) or `option` (a name)".into())),
        };
        resolved.push((parameter, value));
    }
    for (parameter, value) in &resolved {
        plugin
            .set_parameter(parameter.id, *value)
            .map_err(|e| format!("\"{}\" could not be changed: {e}", parameter.name))?;
    }
    Ok(resolved
        .iter()
        .map(|(parameter, _)| {
            let now = plugin.get_parameter(parameter.id).unwrap_or(parameter.value);
            describe(plugin, parameter, now, false)
        })
        .collect())
}

/// Runs `work` on one of a track's loaded plugins. Main thread only.
fn with_plugin<R>(track: u32, effect: bool, work: impl FnOnce(&mut Plugin) -> Result<R, String>) -> Result<R, String> {
    RACK.with_borrow(|rack| {
        let loaded = rack.loaded.get(&(track, effect)).ok_or_else(|| {
            let what = if effect { "an effect plugin" } else { "an instrument plugin" };
            format!("Track {track} has no {what} loaded")
        })?;
        work(&mut lock(&loaded.plugin))
    })
}

/// A page of the settings of one of a track's plugins. Main thread only.
pub fn settings(track: u32, effect: bool, search: &str, offset: usize, limit: usize) -> Result<Settings, String> {
    with_plugin(track, effect, |plugin| list_settings(plugin, search, offset, limit))
}

/// Changes settings of one of a track's plugins, and stores the plugin's new
/// state in the song so the change is saved with it. Main thread only.
pub fn change_settings(app: &AppState, track: u32, effect: bool, changes: &[Change]) -> Result<Vec<Setting>, String> {
    let (after, state) = with_plugin(track, effect, |plugin| {
        let after = apply_changes(plugin, changes)?;
        Ok((after, plugin.save_state().ok()))
    })?;
    if let Some(state) = state {
        let state = BASE64.encode(state);
        RACK.with_borrow_mut(|rack| {
            if let Some(loaded) = rack.loaded.get_mut(&(track, effect)) {
                loaded.state = state.clone();
            }
        });
        app.doc().set_plugin_state(track, effect, state);
    }
    Ok(after)
}

/// Closes every window and lets go of every plugin. Main thread only, at exit.
pub fn shut_down() {
    RACK.with_borrow_mut(|rack| {
        for loaded in rack.loaded.values_mut() {
            if let Some(mut window) = loaded.window.take() {
                window.close();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{render, What};
    use crate::project::Command;

    type TestJob = Box<dyn FnOnce() + Send>;

    /// Runs a test's body on the one thread that all plugin tests share.
    ///
    /// Plugins expect to be loaded from a single thread (in the app, the main
    /// thread). The test runner uses many threads at once, and loading Surge
    /// XT from several of them at the same time crashes, so every test that
    /// touches a real plugin is funnelled through this one.
    fn on_one_thread(body: fn()) {
        static WORKER: std::sync::OnceLock<Mutex<std::sync::mpsc::Sender<TestJob>>> = std::sync::OnceLock::new();
        let worker = WORKER.get_or_init(|| {
            let (jobs, queue) = std::sync::mpsc::channel::<TestJob>();
            std::thread::spawn(move || {
                for job in queue {
                    job();
                }
            });
            Mutex::new(jobs)
        });
        let (done, wait) = std::sync::mpsc::channel();
        let job: TestJob = Box::new(move || {
            let _ = done.send(std::panic::catch_unwind(body));
        });
        worker.lock().unwrap_or_else(|p| p.into_inner()).send(job).unwrap();
        if let Err(panic) = wait.recv().unwrap() {
            std::panic::resume_unwind(panic);
        }
    }

    const SURGE: &str = "/Library/Audio/Plug-Ins/VST3/Surge XT.vst3";
    const SURGE_EFFECTS: &str = "/Library/Audio/Plug-Ins/VST3/Surge XT Effects.vst3";

    #[test]
    fn an_effect_plugin_changes_a_tracks_sound_live_and_in_the_export() {
        on_one_thread(an_effect_plugin_changes_a_tracks_sound_live_and_in_the_export_body);
    }

    fn an_effect_plugin_changes_a_tracks_sound_live_and_in_the_export_body() {
        if !std::path::Path::new(SURGE_EFFECTS).exists() {
            return;
        }
        // One kick on the first step, nothing else. Surge XT Effects starts as a delay,
        // so with it the kick should come back again after the dry hit has ended.
        let mut p = Project::empty();
        p.apply(Command::AddTrack { sound: crate::project::Sound::Kick }).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::SetStep { track, pattern: 0, step: 0, on: true }).unwrap();
        p.apply(Command::SetSongRow { track, bar: 0, patterns: "A".into() }).unwrap();
        let dry = render(&p, What::Song);

        let slot = PluginSlot {
            path: SURGE_EFFECTS.into(),
            name: "Surge XT Effects".into(),
            vendor: "Surge Synth Team".into(),
            state: String::new(),
        };
        p.apply(Command::SetEffect { track, plugin: Some(slot) }).unwrap();
        let wet = render(&p, What::Song);
        assert_eq!(wet.len(), dry.len());
        assert!(wet.iter().all(|s| s.is_finite() && s.abs() <= 1.0));

        // The kick lasts 0.45 s. Listen from 0.6 s to 1.6 s (interleaved stereo samples).
        let later = 52_920..141_120;
        assert!(energy(&dry[later.clone()]) < 1.0e-6, "the plain kick is long over");
        let echoes = energy(&wet[later]);
        // The delay cuts the low end out of its repeats, so a kick's echoes are quiet but clearly there.
        assert!(echoes > 1.0e-4, "the plugin's echoes are still sounding ({echoes})");
        // Its default setting is half plain sound, half effect, so the hit itself is quieter.
        assert!(energy(&wet) < energy(&dry) * 0.8, "the plugin changed the sound");
        assert!(energy(&wet[..8820]) > 0.5, "and the hit itself is still there");

        // The offline loader keeps instruments and effects apart.
        let offline = Offline::new(&p, 44_100.0);
        assert_eq!((offline.instruments.len(), offline.effects.len()), (0, 1));
        assert!(offline.problems.is_empty());
    }

    /// These tests need a real plugin. Without Surge XT installed they pass without checking anything.
    fn surge() -> Option<PluginSlot> {
        std::path::Path::new(SURGE).exists().then(|| PluginSlot {
            path: SURGE.into(),
            name: "Surge XT".into(),
            vendor: "Surge Synth Team".into(),
            state: String::new(),
        })
    }

    fn energy(samples: &[f32]) -> f32 {
        samples.iter().map(|s| s * s).sum()
    }

    fn by(name: &str) -> Change {
        Change { id: None, name: Some(name.into()), value: None, option: None }
    }

    #[test]
    fn a_plugins_settings_can_be_searched_and_changed() {
        on_one_thread(a_plugins_settings_can_be_searched_and_changed_body);
    }

    fn a_plugins_settings_can_be_searched_and_changed_body() {
        if !std::path::Path::new(SURGE_EFFECTS).exists() {
            return;
        }
        let slot = PluginSlot {
            path: SURGE_EFFECTS.into(),
            name: "Surge XT Effects".into(),
            vendor: String::new(),
            state: String::new(),
        };
        let mut host = host(44_100.0).unwrap();
        let shared = load(&mut host, &slot).unwrap();
        let mut plugin = lock(&shared);

        // Everything, then a search. Words can be in any order and any case.
        let all = list_settings(&plugin, "", 0, 100).unwrap();
        assert!(all.total >= 10 && all.matching == all.total && all.settings.len() == all.total);
        let found = list_settings(&plugin, "TIME delay", 0, 100).unwrap();
        let names: Vec<&str> = found.settings.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Delay Time Left", "Delay Time Right"]);
        assert!(found.settings[0].shown.contains("ms"), "shown the plugin's way: {}", found.settings[0].shown);
        assert_eq!(list_settings(&plugin, "no such thing", 0, 100).unwrap().matching, 0);
        // Paging.
        let page = list_settings(&plugin, "", 2, 3).unwrap();
        assert_eq!((page.offset, page.settings.len()), (2, 3));
        assert_eq!(page.settings[0].id, all.settings[2].id);

        // The effect type is a choice; its options are spelled out when few settings are shown.
        let kind = list_settings(&plugin, "fx type", 0, 10).unwrap().settings.remove(0);
        let choices = kind.options.clone().expect("FX Type lists its options");
        assert!(choices.len() > 20 && choices[0] == "Delay", "{choices:?}");
        // Smooth knobs get no list, and an on/off switch gets its two positions.
        let mix = list_settings(&plugin, "output mix", 0, 10).unwrap().settings.remove(0);
        assert!(mix.options.is_none());
        let bypass = list_settings(&plugin, "bypass", 0, 10).unwrap().settings.remove(0);
        assert_eq!(bypass.options.map(|o| o.len()), Some(2));
        // Every choice can be selected by name and then reads back as itself.
        for choice in &choices {
            let after = apply_changes(&mut plugin, &[Change { option: Some(choice.clone()), ..by("FX Type") }]).unwrap();
            assert_eq!(&after[0].shown, choice);
        }
        apply_changes(&mut plugin, &[Change { option: Some("Delay".into()), ..by("FX Type") }]).unwrap();
        assert_eq!(kind.shown, "Delay");

        // Change a knob by name and number, and a choice by option name, in one go.
        let reverb = choices.iter().find(|c| c.to_lowercase().contains("reverb")).unwrap().clone();
        let after = apply_changes(
            &mut plugin,
            &[
                Change { value: Some(0.25), ..by("Output Mix") },
                Change { option: Some(reverb.clone()), ..by("FX Type") },
            ],
        )
        .unwrap();
        assert!((after[0].value - 0.25).abs() < 0.001 && after[0].shown.contains("25"), "{:?}", after[0]);
        assert_eq!(after[1].shown, reverb);
        let now = list_settings(&plugin, "", 0, 100).unwrap();

        // By id works too, and out-of-range numbers are pulled in.
        let mix = now.settings.iter().find(|s| s.name == "Output Mix").unwrap().id;
        let after = apply_changes(&mut plugin, &[Change { id: Some(mix), name: None, value: Some(7.0), option: None }]).unwrap();
        assert!((after[0].value - 1.0).abs() < 0.001);

        // One wrong change stops the whole batch.
        let before = plugin.get_parameter(mix).unwrap();
        for bad in [
            vec![Change { value: Some(0.1), ..by("Output Mix") }, Change { value: Some(0.5), ..by("Nonexistent") }],
            vec![Change { value: Some(0.1), ..by("Output Mix") }, Change { option: Some("Polka".into()), ..by("FX Type") }],
            vec![Change { value: Some(0.1), ..by("Output Mix") }, by("FX Type")],
            vec![Change { value: Some(0.1), ..by("Output Mix") }, Change { option: Some("Loud".into()), ..by("Output Mix") }],
            vec![Change { id: None, name: None, value: Some(0.5), option: None }],
            vec![],
        ] {
            let error = apply_changes(&mut plugin, &bad).unwrap_err();
            assert!(bad.is_empty() || error.contains("nothing was changed"), "{error}");
            assert_eq!(plugin.get_parameter(mix).unwrap(), before);
        }
        let error = apply_changes(&mut plugin, &[Change { option: Some("Polka".into()), ..by("FX Type") }]).unwrap_err();
        assert!(error.contains("Delay"), "the error lists the real options: {error}");
    }

    #[test]
    fn a_big_plugins_settings_stay_manageable() {
        on_one_thread(a_big_plugins_settings_stay_manageable_body);
    }

    fn a_big_plugins_settings_stay_manageable_body() {
        let Some(slot) = surge() else { return };
        let mut host = host(44_100.0).unwrap();
        let shared = load(&mut host, &slot).unwrap();
        let plugin = lock(&shared);
        let started = std::time::Instant::now();
        let page = list_settings(&plugin, "", 0, 40).unwrap();
        assert!(page.total > 500, "Surge XT has a great many settings ({})", page.total);
        assert_eq!(page.settings.len(), 40, "but only a page is returned");
        assert!(page.settings.iter().all(|s| s.options.is_none()), "and options are left out of long pages");
        let found = list_settings(&plugin, "cutoff", 0, 40).unwrap();
        assert!(found.matching > 0 && found.matching < page.total);
        println!("Surge XT: {} settings, {} match 'cutoff', listed in {:?}", page.total, found.matching, started.elapsed());
    }

    #[test]
    fn installed_plugins_are_found_and_sorted_into_instruments_and_effects() {
        on_one_thread(installed_plugins_are_found_and_sorted_into_instruments_and_effects_body);
    }

    fn installed_plugins_are_found_and_sorted_into_instruments_and_effects_body() {
        let Some(slot) = surge() else { return };
        let found = discover().unwrap();
        let synth = found.iter().find(|p| p.path == slot.path).expect("Surge XT is listed");
        assert!(synth.instrument && synth.has_window);
        assert_eq!(synth.name, "Surge XT");
        if let Some(effects) = found.iter().find(|p| p.name == "Surge XT Effects") {
            assert!(!effects.instrument, "an effect is not offered as an instrument");
        }
    }

    #[test]
    fn a_plugin_plays_a_track_in_time_and_in_the_export() {
        on_one_thread(a_plugin_plays_a_track_in_time_and_in_the_export_body);
    }

    fn a_plugin_plays_a_track_in_time_and_in_the_export_body() {
        let Some(slot) = surge() else { return };
        // One synth track: a note on step 4, two steps long. Bar 0 of the song plays it.
        let mut p = Project::empty();
        p.apply(Command::AddSynth).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::AddNote { track, pattern: 0, pitch: 57, start: 4, length: 2 }).unwrap();
        p.apply(Command::SetSongRow { track, bar: 0, patterns: "A".into() }).unwrap();
        let built_in = render(&p, What::Song);

        p.apply(Command::SetPlugin { track, plugin: Some(slot) }).unwrap();
        let with_plugin = render(&p, What::Song);
        assert_eq!(with_plugin.len(), built_in.len());
        assert!(with_plugin != built_in, "the plugin, not the built-in synth, makes the sound");

        // 120 BPM: a step is 5512.5 frames, so the note starts at frame 22050 (sample 44100).
        let start = 44_100;
        assert_eq!(energy(&with_plugin[..start - 200]), 0.0, "silent before the note");
        assert!(energy(&with_plugin[start..start + 8820]) > 0.05, "sounding once it starts");
        assert!(with_plugin.iter().all(|s| s.is_finite() && s.abs() <= 1.0));

        // Rendering twice gives the same notes at the same moments (the sound itself may drift).
        let again = render(&p, What::Song);
        assert_eq!(energy(&again[..start - 200]), 0.0);
        assert!(energy(&again[start..start + 8820]) > 0.05);
    }

    #[test]
    fn a_plugins_settings_survive_being_saved_with_the_song() {
        on_one_thread(a_plugins_settings_survive_being_saved_with_the_song_body);
    }

    fn a_plugins_settings_survive_being_saved_with_the_song_body() {
        let Some(slot) = surge() else { return };
        let mut host = host(44_100.0).unwrap();
        let plugin = load(&mut host, &slot).unwrap();
        // Change something, then save the state the way the app does.
        let (id, before) = {
            let mut plugin = lock(&plugin);
            let parameter = plugin.get_parameters().unwrap().into_iter().find(|p| p.can_automate).unwrap();
            let new = if parameter.value > 0.5 { 0.1 } else { 0.9 };
            plugin.set_parameter(parameter.id, new).unwrap();
            (parameter.id, plugin.get_parameter(parameter.id).unwrap())
        };
        let state = BASE64.encode(lock(&plugin).save_state().unwrap());
        assert!(state.len() > 100 && state.len() < crate::project::MAX_PLUGIN_STATE);
        drop(plugin);

        // A fresh copy loaded with that state has the changed value.
        let restored = load(&mut host, &PluginSlot { state, ..slot.clone() }).unwrap();
        let after = lock(&restored).get_parameter(id).unwrap();
        assert!((after - before).abs() < 0.01, "expected {before}, got {after}");

        // Unreadable settings do not stop the plugin loading.
        assert!(load(&mut host, &PluginSlot { state: "not base64!".into(), ..slot.clone() }).is_ok());
        // A plugin that is not installed gives a clear message.
        let gone = PluginSlot { path: "/nowhere/Missing.vst3".into(), name: "Missing".into(), ..slot };
        assert!(load(&mut host, &gone).err().unwrap().contains("not installed"));
    }

    #[test]
    fn a_song_whose_plugin_is_missing_still_renders() {
        on_one_thread(a_song_whose_plugin_is_missing_still_renders_body);
    }

    fn a_song_whose_plugin_is_missing_still_renders_body() {
        let mut p = Project::starter();
        let track = p.tracks[4].id;
        let gone = PluginSlot {
            path: "/nowhere/Missing.vst3".into(),
            name: "Missing".into(),
            vendor: String::new(),
            state: String::new(),
        };
        p.apply(Command::SetPlugin { track, plugin: Some(gone) }).unwrap();
        let offline = Offline::new(&p, 44_100.0);
        assert!(offline.instruments.is_empty());
        assert!(offline.problems[0].contains("not installed"));
        // The drums are still there; the plugin's track is simply silent.
        assert!(energy(&render(&p, What::Song)) > 1.0);
    }

    /// A look at what Decent Sampler does with instruments in `../instruments`; prints, asserts nothing.
    #[test]
    #[ignore]
    fn decent_sampler_probe() {
        on_one_thread(|| {
            let Some(sampler) = crate::instruments::sampler_path() else { return };
            let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../instruments");
            let found = crate::instruments::find(&folder);
            eprintln!("found: {:?}", found.iter().map(|i| &i.name).collect::<Vec<_>>());
            for instrument in &found {
                let slot = PluginSlot {
                    path: sampler.to_string_lossy().into_owned(),
                    name: "DecentSampler".into(),
                    vendor: "Decidedly".into(),
                    state: crate::instruments::sampler_state(std::path::Path::new(&instrument.path), Default::default()).unwrap(),
                };
                let mut host = host(44_100.0).unwrap();
                let plugin = load(&mut host, &slot).unwrap();
                {
                    let p = lock(&plugin);
                    let info = p.info();
                    eprintln!("{}: ins {} outs {} midi {}", instrument.name, info.audio_inputs, info.audio_outputs, info.has_midi_input);
                }
                let mut buses = lock(&plugin).create_bus_audio_buffers(BLOCK).unwrap();
                eprintln!("  buses: {:?}", buses.outputs.iter().map(|b| (b.active, b.channels.len())).collect::<Vec<_>>());
                for round in 0..3 {
                    let mut sums = vec![0.0f32; buses.outputs.len()];
                    for pitch in (36..=84).step_by(4) {
                        let _ = lock(&plugin).send_midi_event_at(MidiEvent::NoteOn { channel: MidiChannel::Ch1, note: pitch, velocity: 100 }, 0);
                        for _ in 0..20 {
                            lock(&plugin).process_bus_audio(&mut buses).unwrap();
                            for (sum, bus) in sums.iter_mut().zip(&buses.outputs) {
                                *sum += bus.channels.iter().flatten().map(|x| x * x).sum::<f32>();
                            }
                        }
                        let _ = lock(&plugin).send_midi_event_at(MidiEvent::NoteOff { channel: MidiChannel::Ch1, note: pitch, velocity: 0 }, 0);
                    }
                    eprintln!("  round {round}: energy per bus {:?}", &sums[..3.min(sums.len())]);
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                }
            }
        });
    }
}
