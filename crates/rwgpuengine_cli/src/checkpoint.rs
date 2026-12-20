//! Checkpoint I/O for the CLI and the native player. Save contents never
//! select paths on disk. Replace a valid checkpoint only after the new
//! file has been completely written in the same directory.
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use rwgpuengine_core::{codes, diag::Diagnostic, limits::SAVE_BYTES};
use rwgpuengine_data::save::Save;
use rwgpuengine_runtime::Session;

use crate::project::io_err;

pub fn read(path: &Path) -> Result<String, Diagnostic> {
    let name = path.to_string_lossy();
    let error = |e| io_err(&name, &e).in_file(name.as_ref());
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Diagnostic::new(&codes::FILE_NOT_FOUND, "checkpoint not found")
                .in_file(name.as_ref())
                .hint("pass the path of a saved .rwsave file")
        } else {
            error(e)
        }
    })?;
    file.take(SAVE_BYTES.value + 1).read_to_end(&mut bytes).map_err(error)?;
    if bytes.len() > SAVE_BYTES.get() {
        return Err(Diagnostic::new(&codes::SAVE_LIMIT, "checkpoint is too large")
            .in_file(name.as_ref())
            .hint("choose a smaller checkpoint"));
    }
    String::from_utf8(bytes).map_err(|_| {
        Diagnostic::new(&codes::SAVE_INVALID, "checkpoint is not UTF-8")
            .in_file(name.as_ref())
            .hint("choose a .rwsave file exported by the player")
    })
}

pub fn write(path: &Path, session: &Session) -> Result<(), Diagnostic> {
    let name = path.to_string_lossy();
    let text = session.save().map_err(|d| d.in_file(name.as_ref()))?;
    let error = |e| io_err(&name, &e).in_file(name.as_ref());
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            // Do not overwrite project files, unrelated games or links.
            let same_game = || {
                let old = Save::decode(&read(path)?).map_err(|d| d.in_file(name.as_ref()))?;
                let new = Save::decode(&text)?;
                Ok::<_, Diagnostic>(
                    old.game == new.game && old.game_version == new.game_version && old.project == new.project,
                )
            };
            if !meta.is_file() || !same_game().unwrap_or(false) {
                return Err(Diagnostic::new(&codes::ALREADY_EXISTS, "this path already holds a different file")
                    .in_file(name.as_ref())
                    .hint("choose a new checkpoint path or move the old file first"));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(error(e)),
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(error)?;
    }
    let tmp = path.with_file_name(format!(".rwgpu-save-{}.tmp", std::process::id()));
    let mut file = File::create_new(&tmp).map_err(error)?;
    let result = file.write_all(text.as_bytes()).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(error(e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{args, commands};
    use rwgpuengine_runtime::Game;

    #[test]
    fn save_resume_and_preserve_failed_writes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/tiny_town");
        let scratch = std::env::temp_dir().join(format!("rwgpu-cli-save-{}", std::process::id()));
        let path = scratch.join("one.rwsave");
        let name = path.to_str().unwrap();
        let run = |args: &[&str]| {
            let mut fields = vec!["run".to_string(), root.display().to_string()];
            fields.extend(args.iter().map(|s| s.to_string()));
            commands::run(&args::parse(&fields).unwrap(), &Game::data_only)
        };
        assert_eq!(read(&path).unwrap_err().code, "E0001");
        let original = run(&["--frames", "20", "--save", name]);
        assert!(original.ok, "{:?}", original.diagnostics);
        let saved = read(&path).unwrap();
        let loaded = run(&["--load", name]);
        assert!(loaded.ok);
        assert!(original.data.get("state_hash").is_some());
        assert_eq!(original.data.get("state_hash"), loaded.data.get("state_hash"));
        for args in [
            &["--load", name, "--frames", "19"][..],
            &["--load", name, "--seed", "1"],
            &["--load", name, "--undo", "--redo"],
            &["--redo"],
        ] {
            assert_eq!(run(args).diagnostics[0].code, "E0003");
        }
        assert_eq!(run(&["--load", name, "--undo"]).diagnostics[0].code, "E0320");
        assert_eq!(read(&path).unwrap(), saved);
        let resumed = run(&["--load", name, "--frames", "30", "--save", name]);
        assert!(resumed.ok);
        assert_eq!(resumed.data.get("state_hash"), run(&["--frames", "30"]).data.get("state_hash"));
        assert_eq!(Save::decode(&read(&path).unwrap()).unwrap().frame, 30);
        for (bytes, code) in [(vec![255], "E0316"), (vec![0; SAVE_BYTES.get() + 1], "E0318")] {
            fs::write(&path, &bytes).unwrap();
            assert_eq!(run(&["--load", name]).diagnostics[0].code, code);
            assert_eq!(run(&["--frames", "0", "--save", name]).diagnostics[0].code, "E0005");
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        fs::remove_dir_all(scratch).unwrap();
    }
}
