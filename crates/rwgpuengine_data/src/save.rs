//! Portable checkpoint envelope. Only the runtime interprets the journal.
//! Stored paths are VFS keys, never instructions to open files on disk.
use rwgpuengine_core::{
    ENGINE_VERSION, codes,
    diag::Diagnostic,
    hash::{self, Hasher64},
    limits::{SAVE_BYTES, SAVE_FRAMES},
};

use crate::{PROJECT_FILE, Vfs, load::compatible_save, schema::SAVE};

/// The web bundle omits Cargo files and native tooling. Include only the
/// inputs to this run. A new playtest must not invalidate a player's city.
pub fn fingerprint(vfs: &Vfs, scene: &str, script: Option<&str>) -> u64 {
    let mut h = Hasher64::new();
    for path in vfs.paths() {
        if path == PROJECT_FILE || path == scene || Some(path) == script || path.starts_with("prefabs/") {
            let text = vfs.get(path).unwrap_or_default();
            h.str(path);
            if text.contains("\r\n") {
                h.str(&text.replace("\r\n", "\n"));
            } else {
                h.str(text);
            }
        }
    }
    h.finish()
}

#[derive(Debug, PartialEq)]
pub struct Save {
    pub game: String,
    pub game_version: Option<String>,
    pub project: u64,
    pub scene: String,
    pub script: Option<String>,
    pub seed: u64,
    pub frame: u64,
    pub state: u64,
    pub camera: u64,
    pub journal: String,
}

fn invalid() -> Diagnostic {
    Diagnostic::new(&codes::SAVE_INVALID, "invalid checkpoint header or checksum")
        .in_file("save")
        .hint("choose an intact .rwsave file with project-relative scene and input paths")
}

fn limit() -> Diagnostic {
    Diagnostic::new(&codes::SAVE_LIMIT, "checkpoint exceeds the file or replay limit")
        .in_file("save")
        .hint("keep your previous checkpoint and use a shorter recording")
}

fn relative(path: &str) -> bool {
    !path.contains(['\\', ':']) && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn number(s: &str) -> Result<u64, Diagnostic> {
    if s.len() != 16 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    u64::from_str_radix(s, 16).map_err(|_| invalid())
}

impl Save {
    fn validate(&self) -> Result<(), Diagnostic> {
        if self.frame > SAVE_FRAMES.value || self.journal.len() > SAVE_BYTES.get() {
            return Err(limit());
        }
        if !relative(&self.scene)
            || self.script.as_deref().is_some_and(|path| !relative(path))
            || self.game_version.as_deref() == Some("")
            || [&self.scene, &self.game]
                .into_iter()
                .chain(&self.script)
                .chain(&self.game_version)
                .any(|s| s.contains(['\0', '\r', '\n']))
            || self.journal.contains('\0')
        {
            return Err(invalid());
        }
        Ok(())
    }

    /// A successful re-save writes the current engine version. Only a
    /// compatible patch can get through decode and the runtime's replay.
    pub fn encode(&self) -> Result<String, Diagnostic> {
        self.validate()?;
        let mut text = String::new();
        let mut fields = SAVE.fields.iter();
        for value in [
            "1",
            ENGINE_VERSION,
            &self.game,
            self.game_version.as_deref().unwrap_or(""),
            &hash::hex(self.project),
            &self.scene,
            self.script.as_deref().unwrap_or(""),
            &hash::hex(self.seed),
            &self.frame.to_string(),
            &hash::hex(self.state),
            &hash::hex(self.camera),
        ] {
            text.push_str(fields.next().unwrap().name);
            text.push(' ');
            text.push_str(value);
            text.push('\n');
        }
        let checksum = Hasher64::new().bytes(text.as_bytes()).bytes(self.journal.as_bytes()).finish();
        text.push_str(fields.next().unwrap().name);
        text.push(' ');
        text.push_str(&hash::hex(checksum));
        text.push('\n');
        if text.len() + self.journal.len() > SAVE_BYTES.get() {
            return Err(limit());
        }
        text.push_str(&self.journal);
        Ok(text)
    }

    pub fn decode(text: &str) -> Result<Self, Diagnostic> {
        if text.len() > SAVE_BYTES.get() {
            return Err(limit());
        }
        let mut rest = text;
        let mut values = [""; 12];
        let mut header_len = 0;
        for (field, value) in SAVE.fields.iter().zip(&mut values) {
            header_len = text.len() - rest.len();
            let (line, more) = rest.split_once('\n').ok_or_else(invalid)?;
            *value = line.strip_prefix(field.name).and_then(|s| s.strip_prefix(' ')).ok_or_else(invalid)?;
            rest = more;
        }
        let [format, engine, game, game_version, project, scene, script, seed, frame, state, camera, checksum] = values;
        if format != "1" || !compatible_save(engine) {
            return Err(Diagnostic::new(&codes::SAVE_INCOMPATIBLE, "incompatible save format or engine version")
                .in_file("save")
                .hint("open this file with its original game and engine version"));
        }
        let actual = Hasher64::new().bytes(&text.as_bytes()[..header_len]).bytes(rest.as_bytes()).finish();
        if actual != number(checksum)? || !frame.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        let save = Save {
            game: game.into(),
            game_version: (!game_version.is_empty()).then(|| game_version.into()),
            project: number(project)?,
            scene: scene.into(),
            script: (!script.is_empty()).then(|| script.into()),
            seed: number(seed)?,
            frame: frame.parse().map_err(|_| invalid())?,
            state: number(state)?,
            camera: number(camera)?,
            journal: rest.into(),
        };
        save.validate()?;
        Ok(save)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Save {
        Save {
            game: "Lake City".into(),
            game_version: Some("0.1.2".into()),
            project: 99,
            scene: "scenes/été.toml".into(),
            script: Some("tests/a b.toml".into()),
            seed: u64::MAX,
            frame: SAVE_FRAMES.value,
            state: 0,
            camera: 4,
            journal: "20 i 1 1 0 0\n".into(),
        }
    }

    #[test]
    fn envelope_detects_damage_to_header_and_journal() {
        let mut save = example();
        assert_eq!(SAVE.fields.len(), 12);
        let text = save.encode().unwrap();
        assert_eq!(Save::decode(&text).unwrap(), save);
        for bad in [text.replace("Lake", "Hill"), text.replace("20 i", "21 i"), text.replace("seed ", "bad ")] {
            assert_eq!(Save::decode(&bad).unwrap_err().code, "E0316");
        }
        for bad in [text.replace("format 1", "format 9"), text.replace(ENGINE_VERSION, "99.0.0")] {
            assert_eq!(Save::decode(&bad).unwrap_err().code, "E0317");
        }
        for bad in ["a\nb", "/etc", "../outside", "test/../q", "C:/game", "a\\b"] {
            save.scene = bad.into();
            assert_eq!(save.encode().unwrap_err().code, "E0316");
        }
    }

    #[test]
    fn boundaries_and_patch_migration() {
        use crate::load::compatible;
        let changes = &[(1, 1, 2)];
        assert!(compatible((1, 1, Some(2)), "1.1.4", changes));
        assert!(!compatible((1, 1, Some(1)), "1.1.4", changes));
        assert!(!compatible((1, 1, Some(5)), "1.1.4", changes));
        assert!(!compatible((1, 1, Some(2)), "1.2.0", changes));
        let mut s = example();
        s.script = None;
        s.journal.clear();
        let remaining = SAVE_BYTES.get() - s.encode().unwrap().len();
        s.journal = "x".repeat(remaining);
        let mut text = s.encode().unwrap();
        assert_eq!(Save::decode(&text).unwrap(), s);
        text.push('a');
        assert_eq!(Save::decode(&text).unwrap_err().code, "E0318");
        s.journal.clear();
        s.frame += 1;
        assert_eq!(s.encode().unwrap_err().code, "E0318");
    }

    #[test]
    fn native_and_browser_share_the_same_project_key() {
        let mut files = Vfs::new();
        files.insert(PROJECT_FILE, "a\n");
        files.insert("prefabs/tree.toml", "pine");
        let key = |f: &Vfs| fingerprint(f, "scene.toml", Some("tests/input.toml"));
        let browser = key(&files);
        files.insert("Cargo.toml", "other");
        files.insert("tests/unrelated.toml", "other");
        files.insert(PROJECT_FILE, "a\r\n");
        assert_eq!(key(&files), browser);
        files.insert("prefabs/tree.toml", "oak");
        assert_ne!(key(&files), browser);
        files.insert("prefabs/tree.toml", "pine");
        files.insert("tests/input.toml", "tap");
        assert_ne!(key(&files), browser);
    }
}
