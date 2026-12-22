use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Write};
use std::path::PathBuf;

use directories::ProjectDirs;
use fs2::FileExt;

use crate::model::Data;

pub struct Storage {
    path: PathBuf,
    _lock: File,
}

impl Storage {
    pub fn open() -> Result<(Self, Data), String> {
        let dirs = ProjectDirs::from("", "", "Fighter Management Tracker")
            .ok_or_else(|| "Could not determine the application data directory.".to_owned())?;
        Self::open_at(dirs.data_local_dir().to_owned())
    }

    pub(crate) fn open_at(directory: PathBuf) -> Result<(Self, Data), String> {
        fs::create_dir_all(&directory)
            .map_err(|e| format!("Could not create {}: {e}", directory.display()))?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("tracker.lock"))
            .map_err(|e| format!("Could not open the data lock: {e}"))?;
        lock.try_lock_exclusive()
            .map_err(|e| format!("Could not lock the data. Is another copy running? {e}"))?;
        let path = directory.join("tracker.json");
        let data = match File::open(&path) {
            Ok(file) => serde_json::from_reader(BufReader::new(file))
                .map_err(|e| format!("Could not read {}: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Data::default(),
            Err(e) => return Err(format!("Could not open {}: {e}", path.display())),
        };
        data.validate()
            .map_err(|e| format!("Invalid data in {}: {e}", path.display()))?;
        Ok((Self { path, _lock: lock }, data))
    }

    pub fn save(&self, data: &Data) -> Result<(), String> {
        data.validate()?;
        let directory = self
            .path
            .parent()
            .ok_or_else(|| "Invalid data path.".to_owned())?;
        let mut temp = tempfile::NamedTempFile::new_in(directory)
            .map_err(|e| format!("Could not create temporary data file: {e}"))?;
        serde_json::to_writer_pretty(&mut temp, data)
            .map_err(|e| format!("Could not serialize data: {e}"))?;
        temp.write_all(b"\n")
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| format!("Could not flush data to disk: {e}"))?;
        temp.persist(&self.path)
            .map_err(|e| format!("Could not replace {}: {}", self.path.display(), e.error))?;
        Ok(())
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_and_reopens_data_and_prevents_simultaneous_writers() {
        let dir = tempfile::tempdir().unwrap();
        let (storage, mut data) = Storage::open_at(dir.path().into()).unwrap();
        data.people.push(crate::model::Person {
            id: 1,
            name: "Test".into(),
            position: "PI".into(),
            birth_month: 0,
            previous_combat: 4.0,
            previous_flight: Default::default(),
            entries: vec![],
        });
        storage.save(&data).unwrap();
        assert!(Storage::open_at(dir.path().into()).is_err());
        drop(storage);
        let (_, loaded) = Storage::open_at(dir.path().into()).unwrap();
        assert_eq!(loaded.people[0].name, "Test");
        assert_eq!(loaded.people[0].previous_combat, 4.0);
    }

    #[test]
    fn invalid_existing_data_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tracker.json");
        fs::write(&path, b"not valid json").unwrap();
        assert!(Storage::open_at(dir.path().into()).is_err());
        assert_eq!(fs::read(path).unwrap(), b"not valid json");
    }
}
