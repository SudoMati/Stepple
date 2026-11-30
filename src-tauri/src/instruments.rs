//! Sampled instruments: libraries of recorded notes (a real piano, a choir)
//! that the free Decent Sampler plugin plays. This module finds instrument
//! files on disk and turns one into plugin settings, so an instrument can be
//! chosen from a list instead of through the plugin's own window.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use std::path::{Path, PathBuf};

/// Where the Decent Sampler plugin lives when installed, per system.
pub fn sampler_path() -> Option<PathBuf> {
    let mut places = vec![PathBuf::from("/Library/Audio/Plug-Ins/VST3/DecentSampler.vst3")];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        places.push(home.join("Library/Audio/Plug-Ins/VST3/DecentSampler.vst3"));
        places.push(home.join(".vst3/DecentSampler.vst3"));
    }
    if let Some(common) = std::env::var_os("CommonProgramFiles") {
        places.push(PathBuf::from(common).join("VST3/DecentSampler.vst3"));
    }
    places.into_iter().find(|p| p.exists())
}

/// An instrument found on disk.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Instrument {
    pub name: String,
    /// The library (folder) it came in, for telling apart instruments with the same name.
    pub library: String,
    /// The instrument's `.dspreset` file.
    pub path: String,
    /// The lowest and highest note it can play (MIDI numbers); notes outside make no sound.
    pub low: u8,
    pub high: u8,
}

/// Changes to an instrument's own settings, made when it is put on a track.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tweaks {
    /// Seconds a note takes to reach full loudness.
    pub fade_in: Option<f32>,
    /// Seconds a note takes to die away after it ends.
    pub fade_out: Option<f32>,
}

/// The value of attribute `name` in the text of one XML tag.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(found) = tag[from..].find(&format!("{name}=\"")) {
        let at = from + found;
        let value = at + name.len() + 2;
        // Not the tail end of a longer name, such as `minValue` when looking for `value`.
        if at == 0 || tag.as_bytes()[at - 1].is_ascii_whitespace() {
            return tag[value..].find('"').map(|end| &tag[value..value + end]);
        }
        from = value;
    }
    None
}

/// The text of a tag with attribute `name` set to `value` (added if it was not there).
fn with_attr(tag: &str, name: &str, value: &str) -> String {
    match attr(tag, name) {
        Some(old) => {
            let start = old.as_ptr() as usize - tag.as_ptr() as usize;
            format!("{}{}{}", &tag[..start], value, &tag[start + old.len()..])
        }
        None => {
            let end = tag.rfind("/>").or_else(|| tag.rfind('>')).unwrap_or(tag.len());
            format!("{} {name}=\"{value}\"{}", tag[..end].trim_end(), &tag[end..])
        }
    }
}

/// Rewrites every `<name ...>` opening tag in `text` with `change`.
fn each_tag(text: &str, name: &str, mut change: impl FnMut(&str) -> String) -> String {
    let open = format!("<{name}");
    let mut out = String::with_capacity(text.len() + 64);
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        let is_tag = after.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/');
        let Some(end) = after.find('>') else { break };
        out.push_str(&rest[..at]);
        let tag = &rest[at..at + open.len() + end + 1];
        if is_tag {
            out.push_str(&change(tag));
        } else {
            out.push_str(tag);
        }
        rest = &rest[at + open.len() + end + 1..];
    }
    out.push_str(rest);
    out
}

/// The lowest and highest note an instrument description covers.
fn range(text: &str) -> (u8, u8) {
    let (mut low, mut high) = (127u8, 0u8);
    each_tag(text, "sample", |tag| {
        let number = |name: &str| attr(tag, name).and_then(|v| v.trim().parse::<u8>().ok());
        let root = number("rootNote");
        if let Some(lo) = number("loNote").or(root) {
            low = low.min(lo);
        }
        if let Some(hi) = number("hiNote").or(root) {
            high = high.max(hi);
        }
        String::new()
    });
    if low <= high { (low, high) } else { (0, 127) }
}

/// Applies `tweaks` to an instrument description. The fades are written
/// both where the sampler reads them and on the instrument's own knobs for
/// them (if it has any), because whichever is applied last wins.
fn tweaked(text: &str, tweaks: Tweaks) -> String {
    let mut text = text.to_string();
    for (seconds, attribute, parameter) in [(tweaks.fade_in, "attack", "ENV_ATTACK"), (tweaks.fade_out, "release", "ENV_RELEASE")] {
        let Some(seconds) = seconds else { continue };
        let value = format!("{}", seconds.clamp(0.0, 10.0));
        text = each_tag(&text, "groups", |tag| with_attr(tag, attribute, &value));
        text = each_tag(&text, "group", |tag| if attr(tag, attribute).is_some() { with_attr(tag, attribute, &value) } else { tag.to_string() });
        // A knob bound to the loudness envelope: its tag comes just before its binding.
        let binding = format!("parameter=\"{parameter}\"");
        let mut search = 0;
        while let Some(found) = text[search..].find(&binding) {
            let at = search + found;
            search = at + binding.len();
            let Some(bind_start) = text[..at].rfind("<binding") else { continue };
            if !text[bind_start..at].contains("type=\"amp\"") {
                continue;
            }
            let Some(knob_start) = text[..bind_start].rfind("<control").max(text[..bind_start].rfind("<labeled-knob")) else { continue };
            let Some(knob_len) = text[knob_start..].find('>') else { continue };
            let knob = &text[knob_start..knob_start + knob_len + 1];
            let mut changed = with_attr(knob, "value", &value);
            if attr(&changed, "minValue").and_then(|v| v.parse::<f32>().ok()).is_some_and(|min| min > seconds) {
                changed = with_attr(&changed, "minValue", "0");
            }
            search = (search as isize + changed.len() as isize - knob.len() as isize) as usize;
            text.replace_range(knob_start..knob_start + knob_len + 1, &changed);
        }
    }
    text
}

/// Unpacks instrument libraries that are still in their `.dslibrary` wrapping
/// (a zip file) into a folder of the same name next to them, once.
pub fn unpack(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dsbundle")) {
                unpack(&path);
            }
            continue;
        }
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dslibrary")) {
            continue;
        }
        let target = path.with_extension("");
        if target.exists() {
            continue;
        }
        let unpacked = std::fs::File::open(&path)
            .map_err(|e| e.to_string())
            .and_then(|file| zip::ZipArchive::new(file).map_err(|e| e.to_string()))
            .and_then(|mut archive| archive.extract(&target).map_err(|e| e.to_string()));
        if let Err(e) = unpacked {
            eprintln!("instruments: could not unpack {}: {e}", path.display());
            let _ = std::fs::remove_dir_all(&target);
        }
    }
}

/// The folders instruments are looked for in: "Stepple Instruments" in the
/// user's home folder (made if missing) and, while developing, the project's.
///
/// Decent Sampler's own library folder is left out on purpose: instruments
/// loaded from there with these settings stay silent (measured with a copy
/// of one that plays fine from elsewhere), presumably because the plugin
/// expects to find them through its own catalogue.
pub fn folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) {
        let own = home.join("Stepple Instruments");
        let _ = std::fs::create_dir_all(&own);
        folders.push(own);
    }
    if cfg!(debug_assertions) {
        folders.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../instruments"));
    }
    folders
}

/// Every instrument in the usual folders. Empty when Decent Sampler is not installed.
pub fn all() -> Vec<Instrument> {
    if sampler_path().is_none() {
        return Vec::new();
    }
    for folder in folders() {
        unpack(&folder);
    }
    let mut found: Vec<Instrument> = folders().iter().flat_map(|folder| find(folder)).collect();
    found.sort_by(|a, b| (a.library.to_lowercase(), a.name.to_lowercase()).cmp(&(b.library.to_lowercase(), b.name.to_lowercase())));
    // The same library in two places (Decent Sampler keeps its own copy of what it opens) is listed once.
    found.dedup_by(|a, b| a.library.eq_ignore_ascii_case(&b.library) && a.name.eq_ignore_ascii_case(&b.name));
    found
}

/// The instrument called `wanted`: its file's path, its name, or "library: name".
pub fn named(wanted: &str) -> Result<Instrument, String> {
    let all = all();
    let key = wanted.trim().to_lowercase();
    let hits: Vec<&Instrument> = all
        .iter()
        .filter(|i| i.path == wanted || i.name.to_lowercase() == key || format!("{}: {}", i.library, i.name).to_lowercase() == key)
        .collect();
    match hits.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(format!("There is no instrument called {wanted}. list_plugins shows the ones that are installed.")),
        _ => Err(format!("More than one instrument is called {wanted}; say which as \"library: name\".")),
    }
}

/// What to put on a synth track so that Decent Sampler plays `instrument`.
pub fn slot(instrument: &Instrument, tweaks: Tweaks) -> Result<crate::project::PluginSlot, String> {
    let sampler = sampler_path().ok_or("Real instruments need the free Decent Sampler plugin, which is not installed")?;
    Ok(crate::project::PluginSlot {
        path: sampler.to_string_lossy().into_owned(),
        name: "DecentSampler".into(),
        vendor: "Decidedly".into(),
        state: sampler_state(Path::new(&instrument.path), tweaks)?,
    })
}

/// Every instrument (`.dspreset` file) in `folder` and the folders inside it.
pub fn find(folder: &Path) -> Vec<Instrument> {
    fn walk(folder: &Path, depth: usize, found: &mut Vec<Instrument>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 5 {
                    walk(&path, depth + 1, found);
                }
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dspreset")) {
                let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                // The library is the folder the file sits in, without Decent Sampler's own endings.
                let library = folder.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let library = library.trim_end_matches(".dsbundle").replace(" [Decent Sampler]", "");
                let (low, high) = std::fs::read(&path).map(|bytes| range(&String::from_utf8_lossy(&bytes))).unwrap_or((0, 127));
                found.push(Instrument { name, library, path: path.to_string_lossy().into_owned(), low, high });
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, 0, &mut found);
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    found
}

/// Sampled instruments come in far quieter than the built-in sounds, so the
/// sampler's own volume starts turned up (4 is about 12 dB louder).
const SAMPLER_VOLUME: &str = "4.0";

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The settings that make Decent Sampler load the instrument in `preset`
/// (a `.dspreset` file), in the form a song stores plugin settings in.
///
/// Decent Sampler keeps the whole instrument description in its settings,
/// next to the folder its sound files are in. So the settings are the file's
/// own text with that folder added, wrapped the way the plugin wraps it.
pub fn sampler_state(preset: &Path, tweaks: Tweaks) -> Result<String, String> {
    let unreadable = |e: std::io::Error| format!("Could not read {}: {e}", preset.display());
    let text = tweaked(&String::from_utf8_lossy(&std::fs::read(preset).map_err(unreadable)?), tweaks);
    let start = text.find("<DecentSampler").ok_or("That is not a Decent Sampler instrument file")?;
    let body = &text[start + "<DecentSampler".len()..];
    let folder = preset.parent().unwrap_or(Path::new("")).to_string_lossy();
    let name = preset.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?> <DecentSampler _presetName=\"{}\" _samplePath=\"{}\" \
         _libraryUrl=\"\" _libraryCanonicalUrl=\"\" _userVolume=\"{SAMPLER_VOLUME}\" _midiInputChannel=\"0\"{}",
        xml_escape(&name),
        xml_escape(&folder),
        body.trim_end()
    );

    // The plugin's own wrapping: a tagged, length-prefixed text, then a fixed tail.
    let mut inner = Vec::new();
    inner.extend_from_slice(b"VC2!");
    inner.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    inner.extend_from_slice(xml.as_bytes());
    inner.extend_from_slice(&[0; 9]);
    inner.extend_from_slice(b"JUCEPrivateData\0\x01\x01Bypass\0\x01\x01\x03\0\x1d\0\0\0\0\0\0\0JUCEPrivateData");
    // And the wrapping our plugin host puts around any plugin's settings.
    let mut state = Vec::new();
    state.extend_from_slice(b"VST3HOST_STATE\0\0");
    state.extend_from_slice(&1u32.to_le_bytes());
    state.extend_from_slice(&(inner.len() as u32).to_le_bytes());
    state.extend_from_slice(&u32::MAX.to_le_bytes());
    state.extend_from_slice(&inner);
    Ok(BASE64.encode(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instruments_are_found_and_turned_into_sampler_settings() {
        let folder = std::env::temp_dir().join(format!("stepple-instruments-{}", std::process::id()));
        let library = folder.join("Tin Whistle [Decent Sampler]").join("Tin Whistle.dsbundle");
        std::fs::create_dir_all(&library).unwrap();
        let preset = library.join("Tin & Whistle.dspreset");
        std::fs::write(&preset, "<?xml version=\"1.0\"?>\n<DecentSampler pluginVersion=\"1\">\n  <groups><group/></groups>\n</DecentSampler>\n").unwrap();
        std::fs::write(folder.join("notes.txt"), "not an instrument").unwrap();

        let found = find(&folder);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].library.as_str()), ("Tin & Whistle", "Tin Whistle"));

        let state = BASE64.decode(sampler_state(&preset, Tweaks::default()).unwrap()).unwrap();
        assert!(state.starts_with(b"VST3HOST_STATE\0\0"));
        let inner = u32::from_le_bytes(state[20..24].try_into().unwrap()) as usize;
        assert_eq!(state.len(), 28 + inner, "the outer length covers everything after the header");
        let text_len = u32::from_le_bytes(state[32..36].try_into().unwrap()) as usize;
        let text = std::str::from_utf8(&state[36..36 + text_len]).unwrap();
        assert!(text.contains("_presetName=\"Tin &amp; Whistle\""), "{text}");
        assert!(text.contains(&format!("_samplePath=\"{}\"", library.display())));
        assert!(text.contains("pluginVersion=\"1\"><groups>") || text.contains("pluginVersion=\"1\">\n  <groups>"));
        assert!(text.ends_with("</DecentSampler>"));
        assert!(state.ends_with(b"JUCEPrivateData"));

        assert!(sampler_state(&folder.join("notes.txt"), Tweaks::default()).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn ranges_are_read_and_fades_are_rewritten_everywhere_they_live() {
        let text = r#"<DecentSampler>
  <ui><tab>
    <control label="A" parameterName="attack" minValue="0.2" maxValue="10" value="4.9">
      <binding type="amp" level="instrument" position="0" parameter="ENV_ATTACK"/>
    </control>
    <labeled-knob label="Tone" minValue="300" value="22000">
      <binding type="effect" level="instrument" position="0" parameter="FX_FILTER_FREQUENCY"/>
    </labeled-knob>
  </tab></ui>
  <groups attack="4.9" release="1.5">
    <group volume="12dB">
      <sample rootNote="36" loNote="24" hiNote="39" path="a.wav"/>
      <sample rootNote="72" loNote="64" hiNote="75" path="b.wav"/>
      <sample rootNote="80" path="c.wav"/>
    </group>
  </groups>
</DecentSampler>"#;
        assert_eq!(range(text), (24, 80));
        assert_eq!(range("<DecentSampler/>"), (0, 127));

        let quick = tweaked(text, Tweaks { fade_in: Some(0.01), fade_out: None });
        assert!(quick.contains(r#"<groups attack="0.01" release="1.5">"#), "{quick}");
        assert!(quick.contains(r#"<control label="A" parameterName="attack" minValue="0" maxValue="10" value="0.01">"#), "{quick}");
        assert!(quick.contains(r#"<labeled-knob label="Tone" minValue="300" value="22000">"#), "other knobs are left alone");
        let both = tweaked(text, Tweaks { fade_in: None, fade_out: Some(0.3) });
        assert!(both.contains(r#"<groups attack="4.9" release="0.3">"#));
        assert_eq!(tweaked(text, Tweaks::default()), text);

        assert_eq!(attr(r#"<a minValue="3" value="7"/>"#, "value"), Some("7"));
        assert_eq!(with_attr(r#"<a x="1"/>"#, "y", "2"), r#"<a x="1" y="2"/>"#);
        assert_eq!(with_attr("<a>", "y", "2"), r#"<a y="2">"#);
    }
}
