//! Song files on disk: readable JSON with a small header.

use crate::project::Project;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const FORMAT: &str = "stepple-song";
/// Songs saved before the app was named Stepple; still opened, never written.
const OLD_FORMAT: &str = "musicapp-song";
const VERSION: u32 = 1;
/// What song file names end in.
pub const EXTENSION: &str = "stepple";
/// What they ended in at first. Another music app uses it too, so songs are
/// no longer saved with it, only opened.
pub const OLD_EXTENSION: &str = "song";
/// Songs themselves are small, but each plugin's settings are stored inside
/// the file and some plugins keep a lot.
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Serialize)]
struct SongFileRef<'a> {
    format: &'static str,
    version: u32,
    project: &'a Project,
}

#[derive(Deserialize)]
struct SongFile {
    format: String,
    version: u32,
    project: Project,
}

/// Writes the song to `path`. The file is written next to it first and then
/// renamed, so a crash mid-save never leaves a half-written song.
pub fn save(project: &Project, path: &Path) -> Result<(), String> {
    let file = SongFileRef { format: FORMAT, version: VERSION, project };
    let json = serde_json::to_string(&file).map_err(|e| e.to_string())?;

    let mut temp = path.as_os_str().to_owned();
    temp.push(".saving");
    let temp = Path::new(&temp);
    fs::write(temp, json).map_err(|e| format!("Could not write the file: {e}"))?;
    fs::rename(temp, path).map_err(|e| {
        let _ = fs::remove_file(temp);
        format!("Could not write the file: {e}")
    })
}

/// Reads and checks a song file. Files are treated as untrusted: anything
/// that does not fit the app's limits is refused rather than loaded.
pub fn load(path: &Path) -> Result<Project, String> {
    let size = fs::metadata(path).map_err(|e| format!("Could not open the file: {e}"))?.len();
    if size > MAX_FILE_BYTES {
        return Err("That file is too big to be a song".into());
    }
    let json = fs::read_to_string(path).map_err(|e| format!("Could not read the file: {e}"))?;
    let file: SongFile =
        serde_json::from_str(&json).map_err(|_| "That file is not a song from this app".to_string())?;
    if file.format != FORMAT && file.format != OLD_FORMAT {
        return Err("That file is not a song from this app".into());
    }
    if file.version > VERSION {
        return Err("That song was made with a newer version of the app".into());
    }
    file.project.validated()
}

/// Whether `path` is named like a song file, under the current ending or the old one.
pub fn is_song(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION) || e.eq_ignore_ascii_case(OLD_EXTENSION))
}

/// Where the song at `path` is now. The app may still remember a song under
/// its old ending after the file was renamed to the new one.
pub fn locate(path: &Path) -> PathBuf {
    if !path.exists() && path.extension().is_some_and(|e| e == OLD_EXTENSION) {
        let renamed = path.with_extension(EXTENSION);
        if renamed.exists() {
            return renamed;
        }
    }
    path.to_path_buf()
}

/// A dated copy of the song, made automatically while working.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Backup {
    pub path: PathBuf,
    /// When it was made, in seconds since 1970.
    pub made: u64,
}

/// The dated copies in `folder`, newest first.
pub fn backups(folder: &Path) -> Vec<Backup> {
    let mut found: Vec<Backup> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let made = path.file_stem()?.to_str()?.strip_prefix("backup-")?.parse().ok()?;
            is_song(&path).then_some(Backup { path, made })
        })
        .collect();
    found.sort_by(|a, b| b.made.cmp(&a.made));
    found
}

/// Writes a dated copy of `project` into `folder` and keeps only the newest `keep`.
pub fn back_up(project: &Project, folder: &Path, keep: usize) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("Could not make {}: {e}", folder.display()))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    save(project, &folder.join(format!("backup-{now}.{EXTENSION}")))?;
    for old in backups(folder).into_iter().skip(keep) {
        let _ = std::fs::remove_file(old.path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Command;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("stepple-{}-{name}", std::process::id()))
    }

    #[test]
    fn a_saved_song_loads_back_identical() {
        let mut project = Project::starter();
        project.apply(Command::SetBpm { bpm: 97.0 }).unwrap();
        project.apply(Command::CopyPattern { from: 0, to: 3 }).unwrap();
        let path = temp("roundtrip.stepple");
        save(&project, &path).unwrap();
        assert_eq!(load(&path).unwrap(), project);

        // Saving again over an existing file works and leaves no temp file behind.
        save(&project, &path).unwrap();
        let mut leftover = path.as_os_str().to_owned();
        leftover.push(".saving");
        assert!(!Path::new(&leftover).exists());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn songs_from_before_the_rename_still_open() {
        let project = Project::starter();
        let path = temp("old-name.song");
        save(&project, &path).unwrap();
        let json = fs::read_to_string(&path).unwrap();
        assert!(json.contains(FORMAT));
        fs::write(&path, json.replacen(FORMAT, OLD_FORMAT, 1)).unwrap();
        assert_eq!(load(&path).unwrap(), project);
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_song_renamed_to_the_new_ending_is_still_found() {
        let old = temp("moved.song");
        let new = temp("moved.stepple");
        assert_eq!(locate(&old), old, "nothing to find yet");
        save(&Project::starter(), &new).unwrap();
        assert_eq!(locate(&old), new);
        assert_eq!(locate(&new), new);
        save(&Project::starter(), &old).unwrap();
        assert_eq!(locate(&old), old, "the old file wins while it exists");
        fs::remove_file(&old).unwrap();
        fs::remove_file(&new).unwrap();
        assert!(is_song(&old) && is_song(&new) && !is_song(Path::new("a.mid")));
    }

    #[test]
    fn a_loaded_song_can_keep_being_edited() {
        let path = temp("ids.stepple");
        save(&Project::starter(), &path).unwrap();
        let mut project = load(&path).unwrap();
        fs::remove_file(&path).unwrap();

        // New tracks and notes must not reuse ids from the file.
        project.apply(Command::AddSynth).unwrap();
        let mut ids: Vec<u32> = project.tracks.iter().map(|t| t.id).collect();
        ids.dedup();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), project.tracks.len());
    }

    #[test]
    fn files_that_are_not_songs_are_refused() {
        let path = temp("bad.stepple");
        for content in [
            "",
            "hello",
            "{}",
            r#"{"format":"something-else","version":1,"project":{}}"#,
            r#"{"format":"stepple-song","version":1,"project":{"bpm":120}}"#,
        ] {
            fs::write(&path, content).unwrap();
            assert!(load(&path).is_err(), "accepted: {content}");
        }
        fs::remove_file(&path).unwrap();
        assert!(load(&temp("does-not-exist.stepple")).is_err());
    }

    #[test]
    fn songs_that_break_the_limits_are_refused() {
        let good = serde_json::to_value(SongFileRef {
            format: FORMAT,
            version: VERSION,
            project: &Project::starter(),
        })
        .unwrap();
        let path = temp("limits.stepple");
        let check = |label: &str, edit: &dyn Fn(&mut serde_json::Value)| {
            let mut file = good.clone();
            edit(&mut file);
            fs::write(&path, file.to_string()).unwrap();
            assert!(load(&path).is_err(), "accepted a song with {label}");
        };

        check("a newer version", &|f| f["version"] = 99.into());
        check("an invalid key", &|f| f["project"]["root"] = 12.into());
        check("a pattern that does not exist", &|f| f["project"]["tracks"][0]["song"][0] = 8.into());
        check("a short song row", &|f| {
            f["project"]["tracks"][0]["song"].as_array_mut().unwrap().pop();
        });
        check("a missing pattern", &|f| {
            f["project"]["tracks"][0]["source"]["steps"].as_array_mut().unwrap().pop();
        });
        check("too many steps", &|f| {
            f["project"]["tracks"][0]["source"]["steps"][0].as_array_mut().unwrap().push(true.into());
        });
        check("a step kind that does not exist", &|f| {
            f["project"]["tracks"][0]["source"]["steps"][0][0] = 9.into();
        });
        check("a note outside the pattern", &|f| {
            f["project"]["tracks"][4]["source"]["notes"][0][0]["start"] = 16.into();
        });
        check("a note that is too high", &|f| {
            f["project"]["tracks"][4]["source"]["notes"][0][0]["pitch"] = 120.into();
        });
        check("duplicate track ids", &|f| {
            f["project"]["tracks"][1]["id"] = f["project"]["tracks"][0]["id"].clone();
        });
        check("too many tracks", &|f| {
            let track = f["project"]["tracks"][0].clone();
            let tracks = f["project"]["tracks"].as_array_mut().unwrap();
            for id in 1000..1020 {
                let mut extra = track.clone();
                extra["id"] = id.into();
                tracks.push(extra);
            }
        });
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn out_of_range_settings_are_pulled_back_in() {
        let mut file = serde_json::to_value(SongFileRef {
            format: FORMAT,
            version: VERSION,
            project: &Project::starter(),
        })
        .unwrap();
        file["project"]["bpm"] = 9000.into();
        file["project"]["tracks"][0]["volume"] = 5.into();
        let path = temp("clamp.stepple");
        fs::write(&path, file.to_string()).unwrap();
        let project = load(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(project.bpm, 240.0);
        assert_eq!(project.tracks[0].volume, 1.0);
    }

    #[test]
    fn dated_copies_are_listed_newest_first_and_old_ones_go() {
        let folder = std::env::temp_dir().join(format!("stepple-backups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let project = Project::starter();
        for made in [100, 300, 200] {
            // The oldest one still has the old ending.
            let ending = if made == 100 { OLD_EXTENSION } else { EXTENSION };
            save(&project, &folder.join(format!("backup-{made}.{ending}"))).unwrap();
        }
        std::fs::write(folder.join("notes.txt"), "not a backup").unwrap();
        assert_eq!(backups(&folder).iter().map(|b| b.made).collect::<Vec<_>>(), [300, 200, 100]);

        back_up(&project, &folder, 2).unwrap();
        let left = backups(&folder);
        assert_eq!(left.len(), 2);
        assert!(left[0].made > 300 && left[1].made == 300);
        assert!(left[0].path.extension().unwrap() == EXTENSION);
        assert_eq!(load(&left[0].path).unwrap(), project);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
