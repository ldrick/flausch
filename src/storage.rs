//! JSON persistence in the app's data directory. Must not depend on `slint`.

use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::model::{LIBRARY_VERSION, Library, SETTINGS_VERSION, Settings};

const LIBRARY_FILE: &str = "projects.json";
const SETTINGS_FILE: &str = "settings.json";
const PDF_DIR: &str = "pdfs";
const COVER_DIR: &str = "covers";
const PHOTO_DIR: &str = "photos";
const THUMB_DIR: &str = "thumbs";
/// A picked photo before it is converted into the photo directory; removed on start.
const PHOTO_IMPORT: &str = "photo-import.tmp";
/// Temporary files of a backup export or import; removed on start.
const EXPORT_FILE: &str = "export.zip";
const IMPORT_FILE: &str = "import.zip";
const RESTORE_DIR: &str = "restore.tmp";
const INCOMING_PDF: &str = "incoming.pdf";
const INCOMING_TITLE: &str = "incoming.txt";
/// Upper bound for the JSON files in a backup, against broken or malicious files.
const MAX_JSON_SIZE: u64 = 64 * 1024 * 1024;
/// Size limit of a PDF or photo in a backup.
const MAX_FILE_SIZE: u64 = 256 * 1024 * 1024;

#[derive(Clone)]
pub struct Storage {
    dir: PathBuf,
}

/// The contents of a backup ZIP. `settings` is `None` if the backup has none.
#[derive(Debug, PartialEq)]
pub struct Backup {
    pub library: Library,
    pub settings: Option<Settings>,
}

#[derive(Debug)]
pub enum BackupError {
    /// The file is not a Flausch backup (no ZIP, or no readable `projects.json`).
    Invalid,
    /// The backup was written by a newer version of the app.
    TooNew,
    Io(io::Error),
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => f.write_str("not a Flausch backup"),
            Self::TooNew => f.write_str("backup from a newer version"),
            Self::Io(e) => e.fmt(f),
        }
    }
}

impl From<io::Error> for BackupError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl Storage {
    pub fn new(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(dir.join(PDF_DIR))?;
        fs::create_dir_all(dir.join(COVER_DIR))?;
        fs::create_dir_all(dir.join(PHOTO_DIR))?;
        fs::create_dir_all(dir.join(THUMB_DIR))?;
        remove_file(&dir.join(EXPORT_FILE));
        remove_file(&dir.join(PHOTO_IMPORT));
        remove_file(&dir.join(IMPORT_FILE));
        let _ = fs::remove_dir_all(dir.join(RESTORE_DIR));
        Ok(Self { dir })
    }

    pub fn load_library(&self) -> Library {
        let path = self.dir.join(LIBRARY_FILE);
        keep_newer(&path, LIBRARY_VERSION);
        let mut library: Library = load_or_default(&path);
        library.migrate();
        library
    }

    pub fn save_library(&self, library: &Library) -> io::Result<()> {
        write_json(&self.dir.join(LIBRARY_FILE), library)
    }

    pub fn load_settings(&self) -> Settings {
        let path = self.dir.join(SETTINGS_FILE);
        keep_newer(&path, SETTINGS_VERSION);
        let mut settings: Settings = load_or_default(&path);
        settings.migrate();
        settings
    }

    /// True if the projects or the settings were written by a newer Flausch (e.g. after going back to an older
    /// version). Loading them keeps a copy of each first (`keep_newer`), because this version drops what it doesn't
    /// know when it saves.
    pub fn has_newer_data(&self) -> bool {
        file_version(&self.dir.join(LIBRARY_FILE)) > LIBRARY_VERSION
            || file_version(&self.dir.join(SETTINGS_FILE)) > SETTINGS_VERSION
    }

    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        write_json(&self.dir.join(SETTINGS_FILE), settings)
    }

    pub fn pdf_path(&self, file: &str) -> PathBuf {
        self.dir.join(PDF_DIR).join(file)
    }

    /// File name for a newly imported PDF. Unique per import so that a replaced PDF never
    /// collides with the one it replaces.
    pub fn new_pdf_file(project_id: u64, now_nanos: u128) -> String {
        format!("{project_id}-{now_nanos:x}.pdf")
    }

    /// Thumbnail of the first page of the PDF `file`, see `pdf::Covers`.
    pub fn cover_path(&self, file: &str) -> PathBuf {
        self.dir.join(COVER_DIR).join(format!("{file}.png"))
    }

    /// Removes the PDF and its cover.
    pub fn remove_pdf(&self, file: &str) {
        remove_file(&self.pdf_path(file));
        remove_file(&self.cover_path(file));
    }

    pub fn photo_path(&self, file: &str) -> PathBuf {
        self.dir.join(PHOTO_DIR).join(file)
    }

    /// File name for a new photo of a project, unique per photo.
    pub fn new_photo_file(project_id: u64, now_nanos: u128) -> String {
        format!("{project_id}-{now_nanos:x}.jpg")
    }

    /// Small copy of the photo `file` for the project screen, see `photo::Thumbs`.
    pub fn thumb_path(&self, file: &str) -> PathBuf {
        self.dir.join(THUMB_DIR).join(file)
    }

    /// Where a picked or taken photo is copied to before it is converted.
    pub fn photo_import_path(&self) -> PathBuf {
        self.dir.join(PHOTO_IMPORT)
    }

    /// Removes the photo and its thumbnail.
    pub fn remove_photo(&self, file: &str) {
        remove_file(&self.photo_path(file));
        remove_file(&self.thumb_path(file));
    }

    /// Where a PDF opened or shared from another app waits until the user decides where it goes,
    /// and the file with its title. Static, because Android writes them before the app starts.
    pub fn incoming_paths(dir: &Path) -> (PathBuf, PathBuf) {
        (dir.join(INCOMING_PDF), dir.join(INCOMING_TITLE))
    }

    /// The path and title of a waiting PDF, see `incoming_paths`.
    pub fn incoming(&self) -> Option<(PathBuf, String)> {
        let (pdf, title) = Self::incoming_paths(&self.dir);
        if !pdf.is_file() {
            return None;
        }
        let title = fs::read_to_string(title).unwrap_or_default();
        let title = match title.trim() {
            "" => "document.pdf".to_owned(),
            title => title.to_owned(),
        };
        Some((pdf, title))
    }

    /// Moves the waiting PDF into the PDF directory as `file`.
    pub fn adopt_incoming(&self, file: &str) -> io::Result<()> {
        let (pdf, title) = Self::incoming_paths(&self.dir);
        fs::rename(pdf, self.pdf_path(file))?;
        remove_file(&title);
        Ok(())
    }

    pub fn discard_incoming(&self) {
        let (pdf, title) = Self::incoming_paths(&self.dir);
        remove_file(&pdf);
        remove_file(&title);
    }

    /// Where a backup is written before it is copied to the place the user chose.
    pub fn export_path(&self) -> PathBuf {
        self.dir.join(EXPORT_FILE)
    }

    /// Where a chosen backup is copied to before it is read.
    pub fn import_path(&self) -> PathBuf {
        self.dir.join(IMPORT_FILE)
    }

    /// Writes a backup ZIP with the projects, the settings and every PDF and photo of a project. A photo whose file
    /// is gone is left out (`read_backup` then drops it).
    pub fn export(&self, library: &Library, settings: &Settings, path: &Path) -> io::Result<()> {
        let mut zip = ZipWriter::new(fs::File::create(path)?);
        let json = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        // PDFs are compressed already.
        let pdf = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(true);
        zip.start_file(LIBRARY_FILE, json)?;
        serde_json::to_writer_pretty(&mut zip, library)?;
        zip.start_file(SETTINGS_FILE, json)?;
        serde_json::to_writer_pretty(&mut zip, settings)?;
        for file in library.patterns.iter().filter_map(|p| p.pdf.as_ref()) {
            let mut source = fs::File::open(self.pdf_path(&file.file))?;
            zip.start_file(format!("{PDF_DIR}/{}", file.file), pdf)?;
            io::copy(&mut source, &mut zip)?;
        }
        for photo in library.projects.iter().flat_map(|p| &p.photos) {
            let mut source = match fs::File::open(self.photo_path(&photo.file)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                source => source?,
            };
            zip.start_file(format!("{PHOTO_DIR}/{}", photo.file), pdf)?;
            io::copy(&mut source, &mut zip)?;
        }
        zip.finish()?.sync_all()
    }

    /// Reads and checks a backup without changing any data. Patterns whose PDF is missing in the
    /// backup keep their parts but lose the PDF; photos missing in the backup are left out.
    pub fn read_backup(path: &Path) -> Result<Backup, BackupError> {
        let mut zip = ZipArchive::new(fs::File::open(path)?).map_err(|_| BackupError::Invalid)?;
        let mut library: Library = read_json(&mut zip, LIBRARY_FILE).ok_or(BackupError::Invalid)?;
        if library.version > LIBRARY_VERSION {
            return Err(BackupError::TooNew);
        }
        library.migrate();
        let missing: Vec<(u64, u64)> = library
            .patterns
            .iter()
            .filter(|p| {
                p.pdf.as_ref().is_some_and(|pdf| {
                    !is_plain_name(&pdf.file)
                        || zip
                            .index_for_name(&format!("{PDF_DIR}/{}", pdf.file))
                            .is_none()
                })
            })
            .map(|p| (p.id, p.updated))
            .collect();
        for (pattern, updated) in missing {
            library.set_pattern_pdf(pattern, None, updated);
        }
        for project in &mut library.projects {
            project.photos.retain(|photo| {
                is_plain_name(&photo.file)
                    && zip
                        .index_for_name(&format!("{PHOTO_DIR}/{}", photo.file))
                        .is_some()
            });
        }
        // Settings from a newer version are left out; the current ones stay.
        let settings = read_json::<Settings>(&mut zip, SETTINGS_FILE)
            .filter(|s| s.version <= SETTINGS_VERSION)
            .map(|mut s| {
                s.migrate();
                s
            });
        Ok(Backup { library, settings })
    }

    /// Replaces all projects, PDFs, photos and settings with the backup at `path`. Settings stay as they
    /// are if the backup has none.
    pub fn restore(&self, path: &Path) -> Result<Backup, BackupError> {
        let backup = Self::read_backup(path)?;
        let staging = self.dir.join(RESTORE_DIR);
        let _ = fs::remove_dir_all(&staging);
        let pdfs = backup
            .library
            .patterns
            .iter()
            .filter_map(|p| p.pdf.as_ref().map(|pdf| pdf.file.as_str()));
        let photos = backup
            .library
            .projects
            .iter()
            .flat_map(|p| p.photos.iter().map(|photo| photo.file.as_str()));
        let swapped = extract_files(path, PDF_DIR, pdfs, &staging, MAX_FILE_SIZE)
            .and_then(|()| extract_files(path, PHOTO_DIR, photos, &staging, MAX_FILE_SIZE))
            .and_then(|()| Ok(self.swap_dirs(&staging, &[PDF_DIR, PHOTO_DIR])?));
        if let Err(e) = swapped {
            let _ = fs::remove_dir_all(&staging);
            return Err(e);
        }
        let _ = fs::remove_dir_all(&staging);
        for dir in [COVER_DIR, THUMB_DIR] {
            let _ = fs::remove_dir_all(self.dir.join(dir));
            fs::create_dir_all(self.dir.join(dir))?;
        }
        self.save_library(&backup.library)?;
        if let Some(settings) = &backup.settings {
            self.save_settings(settings)?;
        }
        Ok(backup)
    }
}

impl Storage {
    /// Moves each of `names` from `staging` into the data directory, the old ones to `staging/old-<name>`. On an
    /// error, everything moved so far goes back.
    fn swap_dirs(&self, staging: &Path, names: &[&str]) -> io::Result<()> {
        for (i, name) in names.iter().enumerate() {
            let current = self.dir.join(name);
            let old = staging.join(format!("old-{name}"));
            let swapped = fs::rename(&current, &old).and_then(|()| {
                fs::rename(staging.join(name), &current).inspect_err(|_| {
                    let _ = fs::rename(&old, &current);
                })
            });
            if let Err(e) = swapped {
                for name in &names[..i] {
                    let current = self.dir.join(name);
                    let _ = fs::rename(&current, staging.join(name));
                    let _ = fs::rename(staging.join(format!("old-{name}")), &current);
                }
                return Err(e);
            }
        }
        Ok(())
    }
}

/// Extracts the entries `<dir>/<file>` of the backup into `staging/<dir>`; an entry larger than `limit`
/// makes the backup invalid.
fn extract_files<'a>(
    path: &Path,
    dir: &str,
    files: impl Iterator<Item = &'a str>,
    staging: &Path,
    limit: u64,
) -> Result<(), BackupError> {
    let dest = staging.join(dir);
    fs::create_dir_all(&dest)?;
    let mut zip = ZipArchive::new(fs::File::open(path)?).map_err(|_| BackupError::Invalid)?;
    for file in files {
        let mut entry = zip
            .by_name(&format!("{dir}/{file}"))
            .map_err(|_| BackupError::Invalid)?;
        if entry.size() > limit {
            return Err(BackupError::Invalid);
        }
        let mut out = fs::File::create(dest.join(file))?;
        // The size in the archive can lie, so the copy stops at the limit, too.
        if io::copy(&mut (&mut entry).take(limit + 1), &mut out)? > limit {
            return Err(BackupError::Invalid);
        }
        out.sync_all()?;
    }
    Ok(())
}

/// File name for a backup written at `secs` (Unix time), e.g. `flausch-2026-11-10.zip`.
pub fn backup_name(secs: u64) -> String {
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm), in UTC.
    let days = (secs / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("flausch-{year:04}-{month:02}-{day:02}.zip")
}

/// A file name without any directory part, so it stays inside the PDF directory.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\'])
}

fn read_json<T: DeserializeOwned>(zip: &mut ZipArchive<fs::File>, name: &str) -> Option<T> {
    let entry = zip.by_name(name).ok()?;
    let mut data = Vec::new();
    entry.take(MAX_JSON_SIZE).read_to_end(&mut data).ok()?;
    serde_json::from_slice(&data).ok()
}

fn remove_file(path: &Path) {
    if let Err(e) = fs::remove_file(path)
        && e.kind() != io::ErrorKind::NotFound
    {
        eprintln!("flausch: cannot remove {}: {e}", path.display());
    }
}

/// The `version` of a JSON data file, 0 if it has none or can't be read.
fn file_version(path: &Path) -> u32 {
    #[derive(Deserialize)]
    struct Versioned {
        #[serde(default)]
        version: u32,
    }
    fs::read(path)
        .ok()
        .and_then(|data| serde_json::from_slice::<Versioned>(&data).ok())
        .map_or(0, |v| v.version)
}

/// Copies a data file from a newer version than `current` to `<name>.v<version>.json` (once), so nothing is lost
/// when this version saves over it.
fn keep_newer(path: &Path, current: u32) {
    let version = file_version(path);
    if version <= current {
        return;
    }
    let copy = path.with_extension(format!("v{version}.json"));
    if !copy.exists()
        && let Err(e) = fs::copy(path, &copy)
    {
        eprintln!("flausch: cannot keep {}: {e}", path.display());
    }
}

/// Missing files yield the default. Unreadable files are kept as `*.broken` so no data is
/// silently overwritten.
fn load_or_default<T: DeserializeOwned + Default>(path: &Path) -> T {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return T::default(),
        Err(e) => {
            eprintln!("flausch: cannot read {}: {e}", path.display());
            return T::default();
        }
    };
    match serde_json::from_slice(&data) {
        Ok(value) => value,
        Err(e) => {
            eprintln!("flausch: cannot parse {}: {e}", path.display());
            let _ = fs::rename(path, path.with_extension("json.broken"));
            T::default()
        }
    }
}

/// Writes to a temporary file and renames it, so a crash never leaves a half-written file.
fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp)?;
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Language, LineColor, PartSpec, PatternPdf};

    /// Gives the pattern of project `id` the PDF `file`.
    fn set_pdf(library: &mut Library, id: u64, file: &str, title: &str) {
        let pattern = library.get(id).unwrap().pattern;
        let pdf = PatternPdf {
            file: file.into(),
            title: title.into(),
        };
        library.set_pattern_pdf(pattern, Some(pdf), 1);
    }

    /// A storage with one project whose pattern is the PDF `file` with `content`.
    fn with_pdf(dir: &Path, file: &str, content: &[u8]) -> (Storage, Library) {
        let storage = Storage::new(dir.to_path_buf()).unwrap();
        let mut library = Library::default();
        let id = library.create("Hase", 1);
        library
            .add_part(id, &PartSpec::new("Kopf", Some(22)), 1)
            .unwrap();
        set_pdf(&mut library, id, file, "Hase.pdf");
        fs::write(storage.pdf_path(file), content).unwrap();
        storage.save_library(&library).unwrap();
        (storage, library)
    }

    fn zip_with(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
        for (name, data) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn backup_round_trip() {
        let source = tempfile::tempdir().unwrap();
        let (storage, library) = with_pdf(source.path(), "1-a.pdf", b"%PDF-old");
        let settings = Settings {
            language: Language::De,
            ..Settings::default()
        };
        let backup = source.path().join("backup.zip");
        storage.export(&library, &settings, &backup).unwrap();

        let target = tempfile::tempdir().unwrap();
        let (other, _) = with_pdf(target.path(), "9-b.pdf", b"%PDF-other");
        fs::write(other.cover_path("9-b.pdf"), b"png").unwrap();
        let restored = other.restore(&backup).unwrap();

        assert_eq!(restored.library, library);
        assert_eq!(restored.settings, Some(settings.clone()));
        assert_eq!(other.load_library(), library);
        assert_eq!(other.load_settings(), settings);
        assert_eq!(fs::read(other.pdf_path("1-a.pdf")).unwrap(), b"%PDF-old");
        assert!(!other.pdf_path("9-b.pdf").exists());
        assert!(!other.cover_path("9-b.pdf").exists());
        assert!(!target.path().join(RESTORE_DIR).exists());
    }

    #[test]
    fn backups_carry_photos() {
        let source = tempfile::tempdir().unwrap();
        let (storage, mut library) = with_pdf(source.path(), "1-a.pdf", b"%PDF");
        let id = library.projects[0].id;
        library.add_photo(id, "1-a.jpg".into(), 2);
        library.add_photo(id, "1-gone.jpg".into(), 3);
        fs::write(storage.photo_path("1-a.jpg"), b"jpeg").unwrap();
        let backup = source.path().join("backup.zip");
        storage
            .export(&library, &Settings::default(), &backup)
            .unwrap();

        let target = tempfile::tempdir().unwrap();
        let (other, mut old) = with_pdf(target.path(), "9-b.pdf", b"%PDF");
        let id = old.projects[0].id;
        old.add_photo(id, "9-b.jpg".into(), 2);
        fs::write(other.photo_path("9-b.jpg"), b"old").unwrap();
        fs::write(other.thumb_path("9-b.jpg"), b"thumb").unwrap();
        let restored = other.restore(&backup).unwrap();

        let photos: Vec<_> = restored.library.projects[0]
            .photos
            .iter()
            .map(|p| p.file.as_str())
            .collect();
        assert_eq!(photos, ["1-a.jpg"]);
        assert_eq!(fs::read(other.photo_path("1-a.jpg")).unwrap(), b"jpeg");
        assert!(!other.photo_path("9-b.jpg").exists());
        assert!(!other.thumb_path("9-b.jpg").exists());
        assert!(!target.path().join(RESTORE_DIR).exists());
    }

    #[test]
    fn missing_or_unsafe_photos_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.zip");
        let mut library = Library::default();
        let id = library.create("Hase", 1);
        for file in ["missing.jpg", "../evil.jpg", "ok.jpg"] {
            library.add_photo(id, file.into(), 1);
        }
        let json = serde_json::to_vec(&library).unwrap();
        zip_with(
            &path,
            &[
                (LIBRARY_FILE, &json),
                ("photos/../evil.jpg", b"jpeg"),
                ("photos/ok.jpg", b"jpeg"),
            ],
        );
        let backup = Storage::read_backup(&path).unwrap();
        let photos: Vec<_> = backup.library.projects[0]
            .photos
            .iter()
            .map(|p| p.file.as_str())
            .collect();
        assert_eq!(photos, ["ok.jpg"]);
    }

    #[test]
    fn other_files_are_no_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.zip");
        fs::write(&path, b"%PDF-1.7").unwrap();
        assert!(matches!(
            Storage::read_backup(&path),
            Err(BackupError::Invalid)
        ));
        zip_with(&path, &[("other.json", b"{}")]);
        assert!(matches!(
            Storage::read_backup(&path),
            Err(BackupError::Invalid)
        ));
    }

    #[test]
    fn backups_from_newer_versions_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.zip");
        let json = format!(
            r#"{{"version":{},"next_id":1,"projects":[]}}"#,
            LIBRARY_VERSION + 1
        );
        zip_with(&path, &[(LIBRARY_FILE, json.as_bytes())]);
        assert!(matches!(
            Storage::read_backup(&path),
            Err(BackupError::TooNew)
        ));
    }

    #[test]
    fn missing_or_unsafe_pdfs_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.zip");
        let mut library = Library::default();
        for file in ["missing.pdf", "../evil.pdf", "ok.pdf"] {
            let id = library.create(file, 1);
            set_pdf(&mut library, id, file, file);
        }
        let json = serde_json::to_vec(&library).unwrap();
        zip_with(
            &path,
            &[
                (LIBRARY_FILE, &json),
                ("pdfs/../evil.pdf", b"%PDF"),
                ("pdfs/ok.pdf", b"%PDF"),
            ],
        );
        let backup = Storage::read_backup(&path).unwrap();
        let files: Vec<_> = backup
            .library
            .projects
            .iter()
            .map(|p| p.pdf.as_ref().map(|pdf| pdf.file.as_str()))
            .collect();
        assert_eq!(files, [None, None, Some("ok.pdf")]);
        assert_eq!(backup.settings, None);
    }

    #[test]
    fn files_larger_than_the_limit_make_a_backup_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.zip");
        zip_with(
            &path,
            &[("pdfs/a.pdf", b"%PDF-1"), ("pdfs/b.pdf", b"%PDF-1.7")],
        );
        let staging = dir.path().join("staging");
        let files = || ["a.pdf", "b.pdf"].into_iter();
        assert!(extract_files(&path, PDF_DIR, files(), &staging, 8).is_ok());
        assert!(matches!(
            extract_files(&path, PDF_DIR, files(), &staging, 7),
            Err(BackupError::Invalid)
        ));
    }

    #[test]
    fn backup_names_use_the_date() {
        assert_eq!(backup_name(0), "flausch-1970-01-01.zip");
        assert_eq!(backup_name(1_794_337_200), "flausch-2026-11-10.zip");
        assert_eq!(backup_name(951_782_400), "flausch-2000-02-29.zip");
    }

    #[test]
    fn missing_files_load_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::new(dir.path().join("data")).unwrap();
        assert_eq!(storage.load_library(), Library::default());
        assert_eq!(storage.load_settings(), Settings::default());
    }

    #[test]
    fn library_and_settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::new(dir.path().to_path_buf()).unwrap();
        let mut library = Library::default();
        let id = library.create("Mütze", 1);
        let part = library
            .add_part(id, &PartSpec::new("Krempe", Some(12)), 2)
            .unwrap();
        library.increment(id, part, 3);
        storage.save_library(&library).unwrap();
        assert_eq!(storage.load_library(), library);

        let settings = Settings {
            language: Language::De,
            ..Settings::default()
        };
        storage.save_settings(&settings).unwrap();
        assert_eq!(storage.load_settings(), settings);
    }

    #[test]
    fn broken_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::new(dir.path().to_path_buf()).unwrap();
        fs::write(dir.path().join(LIBRARY_FILE), b"{ not json").unwrap();
        assert_eq!(storage.load_library(), Library::default());
        assert!(dir.path().join("projects.json.broken").exists());
    }

    #[test]
    fn older_settings_without_new_fields_load() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::new(dir.path().to_path_buf()).unwrap();
        fs::write(dir.path().join(SETTINGS_FILE), br#"{"version":1}"#).unwrap();
        let settings = storage.load_settings();
        assert!(settings.keep_screen_on);
        assert_eq!(settings.line_color, LineColor::Magenta);
    }

    /// Golden backups: one real backup per released data version, written by that release
    /// (`write_golden_backup`). Exports from every earlier version must stay importable.
    fn golden_backups() -> Vec<PathBuf> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/backups");
        let mut files: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "zip"))
            .collect();
        files.sort();
        files
    }

    /// The first data version that was released (1.0.0).
    const FIRST_RELEASED_LIBRARY_VERSION: u32 = 2;

    #[test]
    fn every_released_data_version_has_a_golden_backup() {
        let versions: Vec<u32> = golden_backups()
            .iter()
            .map(|path| {
                let mut zip = ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
                read_json::<serde_json::Value>(&mut zip, LIBRARY_FILE).unwrap()["version"]
                    .as_u64()
                    .unwrap() as u32
            })
            .collect();
        // The current version gets its backup in the release PR that ships it (see the release skill).
        for version in FIRST_RELEASED_LIBRARY_VERSION..LIBRARY_VERSION {
            assert!(
                versions.contains(&version),
                "no golden backup for data version {version}"
            );
        }
    }

    #[test]
    fn golden_backups_restore() {
        for path in golden_backups() {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let dir = tempfile::tempdir().unwrap();
            let storage = Storage::new(dir.path().to_path_buf()).unwrap();
            let backup = storage
                .restore(&path)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(backup.library.version, LIBRARY_VERSION, "{name}");
            assert_eq!(storage.load_library(), backup.library, "{name}");
            for project in &backup.library.projects {
                let pattern = backup.library.pattern(project.pattern);
                assert!(pattern.is_some(), "{name}: pattern of {}", project.name);
            }
            for pdf in backup
                .library
                .patterns
                .iter()
                .filter_map(|p| p.pdf.as_ref())
            {
                assert!(storage.pdf_path(&pdf.file).exists(), "{name}: {}", pdf.file);
            }
            for photo in backup.library.projects.iter().flat_map(|p| &p.photos) {
                let path = storage.photo_path(&photo.file);
                assert!(path.exists(), "{name}: {}", photo.file);
            }
            if name == "v1.0.1.zip" {
                check_v1_0_1(&backup);
            }
            if name == "v2.0.0.zip" {
                check_v2_0_0(&backup);
            }
            if name == "v2.1.0.zip" {
                check_v2_1_0(&backup);
            }
        }
    }

    /// What 2.1.0 added: the pattern library (shared patterns, one without a project), row reminders, time
    /// tracking, the place in the PDF per part, the measure and the pattern sort.
    fn check_v2_1_0(backup: &Backup) {
        use crate::model::{Measure, PatternSort};
        let library = &backup.library;
        let bunny = &library.projects[0];
        let pattern = library.pattern_of(bunny.id).unwrap();
        assert_eq!(pattern.name, "Bunny");
        assert_eq!(pattern.pdf.as_ref().unwrap().title, "Bunny pattern.pdf");
        let names: Vec<&str> = library
            .projects_of(pattern.id)
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, ["Bunny for Mia", "Amigurumi bunny"]);
        let blanket = library
            .patterns
            .iter()
            .find(|p| p.name == "Granny square blanket")
            .unwrap();
        assert_eq!(blanket.parts[0].name, "Square");
        assert_eq!(library.projects_of(blanket.id).len(), 0);

        let (head, leg) = (&bunny.parts[0], &bunny.parts[1]);
        assert_eq!((head.name.as_str(), head.row), ("Head", 9));
        let reminders: Vec<(&str, &str)> = leg
            .reminders
            .iter()
            .map(|r| (r.rows.as_str(), r.text.as_str()))
            .collect();
        assert_eq!(reminders, [("3-9", "Increase"), ("12", "Stuff the leg")]);
        assert_eq!(leg.reminders[0].every, Some(3));

        let pdf = bunny.pdf.as_ref().unwrap();
        assert_eq!((pdf.page, pdf.line(0), pdf.line(1)), (0, Some(0.4), None));
        let place = leg.place.as_ref().unwrap();
        assert_eq!(
            (place.page, place.zoom, place.scroll_x, place.scroll_y),
            (1, 2.0, 0.25, 0.5)
        );
        assert_eq!(place.lines.get(&1), Some(&0.6));
        assert!(head.place.is_some());

        assert!(bunny.track_time);
        assert_eq!((bunny.time, bunny.time_goal), (1800, Some(36_000)));
        assert!(bunny.timer.is_some());

        let settings = backup.settings.as_ref().unwrap();
        assert_eq!(settings.measure, Some(Measure::Imperial));
        assert_eq!(settings.pattern_sort, PatternSort::Name);
    }

    /// What 2.0.0 added: folders, photos, yarn lines with their colors, hooks, yarn and hooks per
    /// project, and the yarn unit setting.
    fn check_v2_0_0(backup: &Backup) {
        use crate::model::{Status, YarnUnit};
        let library = &backup.library;
        let bunny = &library.projects[0];
        assert_eq!(bunny.name, "Amigurumi bunny");
        assert_eq!(bunny.active().unwrap().name, "Head");
        assert_eq!(
            (bunny.parts[1].quantity, bunny.parts[1].pieces_done),
            (4, 1)
        );
        assert_eq!(bunny.pdf.as_ref().unwrap().lines.get(&0), Some(&0.4));
        let photos: Vec<(&str, u64)> = bunny
            .photos
            .iter()
            .map(|p| (p.file.as_str(), p.added))
            .collect();
        assert_eq!(
            photos,
            [("1-1.jpg", 1_769_913_600), ("1-2.jpg", 1_770_000_000)]
        );
        let folder = &library.folders[0];
        assert_eq!(folder.name, "Toys");
        assert_eq!(bunny.folder, Some(folder.id));

        let line = &library.yarn_lines[0];
        assert_eq!(
            (line.brand.as_str(), line.name.as_str(), line.fiber.as_str()),
            ("Schachenmayr", "Catania", "Cotton")
        );
        assert_eq!((line.weight, line.length), (Some(50), Some(125)));
        assert_eq!(line.hooks, Some((250, 350)));
        let white = &library.yarns[0];
        assert_eq!(white.line, line.id);
        assert_eq!(
            (white.color.as_str(), white.color_code.as_str()),
            ("White", "106")
        );
        assert_eq!(white.swatch.as_deref(), Some("white"));
        assert_eq!((white.quantity, white.opened), (3, 0));
        assert_eq!(bunny.yarns.len(), 1);
        assert_eq!((bunny.yarns[0].yarn, bunny.yarns[0].skeins), (white.id, 1));
        assert_eq!(library.free(white), 100);
        let hook = &library.hooks[0];
        assert_eq!(
            (hook.size, hook.brand.as_str(), hook.kind.as_str()),
            (300, "Clover", "Amour")
        );
        assert_eq!(bunny.hooks, [hook.id]);

        assert_eq!(library.projects[1].name, "Winter hat");
        assert_eq!(library.projects[1].status, Status::Finished);
        // Version 4 made a pattern of each project.
        let pattern = library.pattern_of(bunny.id).unwrap();
        assert_eq!(pattern.name, "Amigurumi bunny");
        assert_eq!(pattern.parts.len(), bunny.parts.len());
        assert_eq!(library.patterns.len(), library.projects.len());
        let settings = backup.settings.as_ref().unwrap();
        assert_eq!(settings.language, Language::De);
        assert!(!settings.haptics);
        assert_eq!(settings.yarn_unit, YarnUnit::Grams);
    }

    /// What 1.0.1 knew: projects with parts (also several pieces), status, notes and a PDF with a
    /// reading line; settings.
    fn check_v1_0_1(backup: &Backup) {
        use crate::model::{Appearance, ProjectSort, Status};
        let library = &backup.library;
        let names: Vec<&str> = library.projects.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            ["Amigurumi bunny", "Winter hat", "Blanket", "Old scarf"]
        );
        let bunny = &library.projects[0];
        assert_eq!(bunny.status, Status::Active);
        assert_eq!(bunny.notes, "Safety eyes 8 mm");
        let parts: Vec<(&str, u32, Option<u32>)> = bunny
            .parts
            .iter()
            .map(|p| (p.name.as_str(), p.row, p.row_goal))
            .collect();
        assert_eq!(
            parts,
            [
                ("Head", 9, Some(17)),
                ("Leg", 5, Some(12)),
                ("Ears", 3, None)
            ]
        );
        assert_eq!(
            (bunny.parts[1].quantity, bunny.parts[1].pieces_done),
            (4, 1)
        );
        assert_eq!(bunny.active().unwrap().name, "Head");
        let pdf = bunny.pdf.as_ref().unwrap();
        assert_eq!(pdf.title, "Bunny pattern.pdf");
        let pattern = library.pattern_of(bunny.id).unwrap();
        assert_eq!(pattern.name, "Amigurumi bunny");
        assert_eq!(pattern.pdf.as_ref().unwrap().file, pdf.file);
        assert!(pdf.show_line);
        assert_eq!(pdf.lines.get(&0), Some(&0.4));
        let statuses: Vec<Status> = library.projects.iter().map(|p| p.status).collect();
        assert_eq!(
            statuses,
            [
                Status::Active,
                Status::Finished,
                Status::Planned,
                Status::Paused
            ]
        );
        assert!(library.folders.is_empty() && library.yarns.is_empty() && library.hooks.is_empty());
        let settings = backup.settings.as_ref().unwrap();
        assert_eq!(settings.version, SETTINGS_VERSION);
        assert_eq!(settings.language, Language::De);
        assert_eq!(settings.appearance, Appearance::Dark);
        assert!(!settings.keep_screen_on && settings.volume_keys);
        assert_eq!(settings.line_color, LineColor::Blue);
        assert_eq!(settings.project_sort, ProjectSort::Name);
    }

    #[test]
    fn data_from_a_newer_version_is_kept_before_it_is_saved_over() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::new(dir.path().to_path_buf()).unwrap();
        let newer = LIBRARY_VERSION + 1;
        let json = format!(r#"{{"version":{newer},"next_id":1,"projects":[],"knitting":"yes"}}"#);
        fs::write(dir.path().join(LIBRARY_FILE), &json).unwrap();
        assert!(storage.has_newer_data());
        let library = storage.load_library();
        storage.save_library(&library).unwrap();
        let copy = dir.path().join(format!("projects.v{newer}.json"));
        assert_eq!(fs::read_to_string(copy).unwrap(), json);
        assert!(!storage.has_newer_data());

        let settings = format!(r#"{{"version":{}}}"#, SETTINGS_VERSION + 1);
        fs::write(dir.path().join(SETTINGS_FILE), &settings).unwrap();
        assert!(storage.has_newer_data());
        storage.load_settings();
        let copy = dir
            .path()
            .join(format!("settings.v{}.json", SETTINGS_VERSION + 1));
        assert_eq!(fs::read_to_string(copy).unwrap(), settings);
    }

    #[test]
    fn settings_from_a_newer_version_are_left_out_of_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.zip");
        let library = r#"{"version":2,"next_id":1,"projects":[]}"#;
        let settings = format!(r#"{{"version":{}}}"#, SETTINGS_VERSION + 1);
        zip_with(
            &path,
            &[
                (LIBRARY_FILE, library.as_bytes()),
                (SETTINGS_FILE, settings.as_bytes()),
            ],
        );
        assert_eq!(Storage::read_backup(&path).unwrap().settings, None);
    }

    /// Two photos of `project`, a day apart.
    fn add_golden_photos(storage: &Storage, lib: &mut Library, project: u64, now: u64) {
        for (nanos, added) in [(1, now - 86_400), (2, now)] {
            let file = Storage::new_photo_file(project, nanos);
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/photo.jpg"),
                storage.photo_path(&file),
            )
            .unwrap();
            lib.add_photo(project, file, added);
        }
    }

    /// The PDF of `project`'s pattern, with a reading line on its first page.
    fn add_golden_pdf(storage: &Storage, lib: &mut Library, project: u64) {
        let file = Storage::new_pdf_file(project, 1);
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pattern.pdf"),
            storage.pdf_path(&file),
        )
        .unwrap();
        set_pdf(lib, project, &file, "Bunny pattern.pdf");
        let pdf = lib.get_mut(project).unwrap().pdf.as_mut().unwrap();
        pdf.show_line = true;
        pdf.set_line(0, 0.4);
    }

    /// `part` is read on page 2, a place of its own in the PDF; then `active` is the active part again.
    fn add_golden_place(lib: &mut Library, project: u64, part: u64, active: u64) {
        lib.activate_part(project, part);
        let pdf = lib.get_mut(project).unwrap().pdf.as_mut().unwrap();
        pdf.set_view(1, 2.0, 0.25, 0.5);
        pdf.set_line(1, 0.6);
        lib.activate_part(project, active);
    }

    /// The pattern of `project` is made a second time, and the library has a pattern without a project.
    fn add_golden_patterns(lib: &mut Library, project: u64, part: u64, now: u64) {
        let pattern = lib.get(project).unwrap().pattern;
        lib.rename_pattern(pattern, "Bunny", now);
        let second = lib.make_again(project, now + 2).unwrap();
        lib.rename(second, "Bunny for Mia", now + 2);
        lib.increment(second, part, now + 2);
        let blanket = lib.create_pattern("Granny square blanket", now);
        lib.add_pattern_part(blanket, &PartSpec::new("Square", Some(8)), now);
    }

    /// Writes the golden backup of the current data version, with everything it knows, to
    /// `$GOLDEN_OUT`. Run it before a release that changes the data version (see the release
    /// skill), and extend it with every new kind of data:
    /// `GOLDEN_OUT=tests/fixtures/backups/vX.Y.Z.zip cargo test --lib write_golden_backup -- --ignored`
    #[test]
    #[ignore = "writes a fixture for a release"]
    fn write_golden_backup() {
        use crate::model::{
            Appearance, HookSpec, Measure, PatternSort, ProjectSort, Reminder, Status,
            StatusFilter, YarnLineSpec, YarnSpec, YarnUnit,
        };
        let out = std::env::var_os("GOLDEN_OUT").expect("GOLDEN_OUT");
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::new(dir.path().to_path_buf()).unwrap();
        let mut lib = Library::default();
        let now = 1_770_000_000;

        let bunny = lib.create("Amigurumi bunny", now);
        lib.set_notes(bunny, "Safety eyes 8 mm", now);
        let head = lib
            .add_part(bunny, &PartSpec::new("Head", Some(17)), now)
            .unwrap();
        let leg = lib
            .add_part(
                bunny,
                &PartSpec {
                    name: "Leg",
                    row_goal: Some(12),
                    quantity: 4,
                    reminders: Some(&[
                        Reminder::new("3-9", Some(3), "Increase").unwrap(),
                        Reminder::new("12", None, "Stuff the leg").unwrap(),
                    ]),
                },
                now,
            )
            .unwrap();
        for _ in 0..12 {
            lib.increment(bunny, leg, now);
        }
        lib.next_piece(bunny, leg, now);
        for _ in 0..9 {
            lib.increment(bunny, head, now);
        }
        lib.activate_part(bunny, head);
        lib.set_track_time(bunny, true, now);
        lib.set_time(bunny, Some(1800), Some(36_000), now);
        lib.start_timer(bunny, now - 600);
        add_golden_pdf(&storage, &mut lib, bunny);
        add_golden_place(&mut lib, bunny, leg, head);
        add_golden_photos(&storage, &mut lib, bunny, now);
        add_golden_patterns(&mut lib, bunny, leg, now);

        let toys = lib.create_folder("Toys");
        lib.move_to_folder(bunny, Some(toys));

        let line = lib.add_yarn_line(
            &YarnLineSpec {
                brand: "Schachenmayr",
                name: "Catania",
                fiber: "Cotton",
                weight: Some(50),
                length: Some(125),
                hooks: (Some(250), Some(350)),
                notes: "",
            },
            now,
        );
        let white = lib
            .add_yarn(
                line,
                &YarnSpec {
                    color: "White",
                    color_code: "106",
                    swatch: Some("white"),
                    notes: "",
                    amount: 150,
                },
                now,
            )
            .unwrap();
        lib.set_project_yarn(bunny, white, 50, now);
        let hook = lib
            .add_hook(
                &HookSpec {
                    size: Some(300),
                    brand: "Clover",
                    kind: "Amour",
                },
                now,
            )
            .unwrap();
        lib.set_project_hook(bunny, hook, true, now);

        let hat = lib.create("Winter hat", now + 1);
        lib.set_status(hat, Status::Finished, now + 1);

        let settings = Settings {
            language: Language::De,
            appearance: Appearance::Dark,
            line_color: LineColor::Blue,
            volume_keys: true,
            haptics: false,
            yarn_unit: YarnUnit::Grams,
            project_filter: StatusFilter::All,
            project_sort: ProjectSort::Name,
            measure: Some(Measure::Imperial),
            pattern_sort: PatternSort::Name,
            ..Settings::default()
        };
        storage.export(&lib, &settings, Path::new(&out)).unwrap();
    }
}
