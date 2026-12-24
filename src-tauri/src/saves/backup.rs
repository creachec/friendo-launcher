//! A backup is a `.zip` with the save folders and a manifest. Restoring never mixes files:
//! the new folder is prepared beside the current one, then they swap places.
use crate::downloads::files::safe_relative;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;

const MANIFEST: &str = "friendo-save.json";
const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_FILES: usize = 20_000;
/// Backups kept per game, besides the ones taken before a restore.
pub const KEEP: usize = 5;
const KEEP_BEFORE_RESTORE: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    Manual,
    Auto,
    BeforeRestore,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub files: usize,
    pub bytes: u64,
    /// When the newest file was written (ms).
    pub newest: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    folder: usize,
    path: String,
    size: u64,
    modified: i64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    version: u32,
    pub title: String,
    pub pc: String,
    pub reason: Reason,
    pub created_at: i64,
    pub stats: Stats,
    /// Same hash, same saves.
    pub hash: String,
    /// The folders in the form of [`super::Places::portable`].
    pub folders: Vec<String>,
    entries: Vec<Entry>,
    /// Empty folders, which some games expect.
    empty: Vec<(usize, String)>,
}

/// One backup kept on this PC.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub id: String,
    pub created_at: i64,
    pub reason: Reason,
    pub pc: String,
    pub stats: Stats,
    pub hash: String,
    #[serde(skip)]
    pub folders: Vec<String>,
}

struct Found {
    folder: usize,
    path: PathBuf,
    relative: String,
    size: u64,
    modified: i64,
}

fn ms(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

type Scan = (Vec<Found>, Vec<(usize, String)>, Stats);

fn scan(folders: &[PathBuf]) -> Result<Scan> {
    let (mut files, mut empty, mut stats) = (vec![], vec![], Stats::default());
    for (folder, root) in folders.iter().enumerate() {
        if !root.exists() {
            continue;
        }
        if fs::symlink_metadata(root)?.file_type().is_symlink() {
            bail!("A pasta {} é um atalho para outra. Escolha a pasta verdadeira.", root.display());
        }
        for entry in WalkDir::new(root).follow_links(false).sort_by_file_name() {
            let entry = entry.with_context(|| format!("não deu para ler {}", root.display()))?;
            if entry.depth() == 0 {
                continue;
            }
            let relative = entry.path().strip_prefix(root)?.components().map(|c| c.as_os_str().to_str()).collect::<Option<Vec<_>>>();
            let relative = relative.ok_or_else(|| anyhow!("um arquivo tem um nome que não dá para guardar"))?.join("/");
            if safe_relative(relative.split('/')).is_none() {
                // Restoring would refuse it, so better to say it now.
                bail!("O arquivo {relative} tem um nome que não dá para guardar.");
            }
            if entry.file_type().is_symlink() {
                bail!("A pasta tem um atalho para outra pasta ({relative}), e restaurar o apagaria.");
            } else if entry.file_type().is_dir() {
                if fs::read_dir(entry.path())?.next().is_none() {
                    empty.push((folder, relative));
                }
            } else {
                let meta = entry.metadata()?;
                let modified = meta.modified().map(ms).unwrap_or(0);
                stats.files += 1;
                stats.bytes += meta.len();
                stats.newest = stats.newest.max(Some(modified));
                files.push(Found { folder, path: entry.into_path(), relative, size: meta.len(), modified });
            }
            if stats.files > MAX_FILES || stats.bytes > MAX_BYTES {
                bail!("A pasta passa de 2 GB ou de 20 mil arquivos. Escolha só a pasta dos saves.");
            }
        }
    }
    Ok((files, empty, stats))
}

pub fn stats(folders: &[PathBuf]) -> Result<Stats> {
    Ok(scan(folders)?.2)
}

/// Copies and says what was copied.
fn copy_hashing(from: &mut dyn Read, to: &mut dyn Write) -> Result<(u64, String)> {
    let (mut hash, mut buf, mut total) = (Sha256::new(), vec![0u8; 128 * 1024], 0u64);
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            return Ok((total, format!("{:x}", hash.finalize())));
        }
        hash.update(&buf[..n]);
        to.write_all(&buf[..n])?;
        total += n as u64;
    }
}

fn hash_of(entries: &[Entry], empty: &[(usize, String)]) -> String {
    let mut lines: Vec<String> = entries
        .iter()
        .map(|e| format!("f\0{}/{}\0{}\n", e.folder, e.path, e.sha256))
        .chain(empty.iter().map(|(folder, path)| format!("d\0{folder}/{path}\n")))
        .collect();
    lines.sort();
    format!("{:x}", Sha256::digest(lines.concat()))
}

/// The hash of the saves as they are now, comparable with [`Backup::hash`].
pub fn current_hash(folders: &[PathBuf]) -> Result<String> {
    let (files, empty, _) = scan(folders)?;
    let mut entries = vec![];
    for f in files {
        let (size, sha256) = copy_hashing(&mut File::open(&f.path)?, &mut std::io::sink())?;
        entries.push(Entry { folder: f.folder, path: f.relative, size, modified: f.modified, sha256 });
    }
    Ok(hash_of(&entries, &empty))
}

pub struct Header<'a> {
    pub title: &'a str,
    pub pc: &'a str,
    pub reason: Reason,
}

/// Backs up the folders into `store`. `None` when they are equal to `last`.
pub fn create(store: &Path, header: &Header, folders: &[PathBuf], portable: Vec<String>, last: Option<&str>) -> Result<Option<Backup>> {
    let (files, empty, stats) = scan(folders)?;
    if files.is_empty() {
        bail!("Não há nenhum save nas pastas escolhidas.");
    }
    fs::create_dir_all(store)?;
    let part = store.join(format!("{}.part", uuid::Uuid::new_v4()));
    let made = (|| -> Result<Manifest> {
        let mut zip = zip::ZipWriter::new(File::create(&part)?);
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut entries = Vec::with_capacity(files.len());
        for f in &files {
            zip.start_file(format!("{}/{}", f.folder, f.relative), options.large_file(f.size > u32::MAX as u64 / 2))?;
            let mut file = File::open(&f.path).with_context(|| format!("não deu para ler {}", f.relative))?;
            let (size, sha256) = copy_hashing(&mut file, &mut zip)?;
            let now = f.path.metadata()?;
            if size != f.size || now.modified().map(ms).unwrap_or(0) != f.modified {
                bail!("O jogo ainda está gravando os saves. Tente de novo daqui a pouco.");
            }
            entries.push(Entry { folder: f.folder, path: f.relative.clone(), size, modified: f.modified, sha256 });
        }
        let manifest = Manifest {
            version: 1,
            title: header.title.into(),
            pc: header.pc.into(),
            reason: header.reason,
            created_at: ms(SystemTime::now()),
            stats,
            hash: hash_of(&entries, &empty),
            folders: portable,
            entries,
            empty,
        };
        zip.start_file(MANIFEST, options)?;
        zip.write_all(&serde_json::to_vec(&manifest)?)?;
        zip.finish()?.sync_all()?;
        Ok(manifest)
    })();
    let manifest = match made {
        Ok(m) if last != Some(m.hash.as_str()) => m,
        other => {
            let _ = fs::remove_file(&part);
            return other.map(|_| None);
        }
    };
    let mut at = manifest.created_at;
    while store.join(format!("{at}.zip")).exists() {
        at += 1;
    }
    let id = format!("{at}.zip");
    fs::rename(&part, store.join(&id))?;
    prune(store);
    Ok(Some(view(id, manifest)))
}

fn view(id: String, m: Manifest) -> Backup {
    Backup { id, created_at: m.created_at, reason: m.reason, pc: m.pc, stats: m.stats, hash: m.hash, folders: m.folders }
}

pub fn read(file: &Path) -> Result<Backup> {
    let id = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(view(id, manifest(&mut open(file)?)?))
}

fn open(file: &Path) -> Result<zip::ZipArchive<File>> {
    zip::ZipArchive::new(File::open(file).context("backup não encontrado")?).context("O backup está danificado.")
}

fn manifest(zip: &mut zip::ZipArchive<File>) -> Result<Manifest> {
    let mut text = Vec::new();
    zip.by_name(MANIFEST).context("Este arquivo não é um backup do Friendo Launcher.")?.take(32 * 1024 * 1024).read_to_end(&mut text)?;
    let m: Manifest = serde_json::from_slice(&text).context("O backup está danificado.")?;
    if m.version != 1 {
        bail!("Este backup é de uma versão mais nova do launcher.");
    }
    let bytes = m.entries.iter().try_fold(0u64, |sum, e| sum.checked_add(e.size));
    if m.entries.len() > MAX_FILES || m.empty.len() > MAX_FILES || !bytes.is_some_and(|b| b <= MAX_BYTES) {
        bail!("O backup é grande demais.");
    }
    Ok(m)
}

/// The backups of one game, the newest first.
pub fn list(store: &Path) -> Vec<Backup> {
    let files = fs::read_dir(store).into_iter().flatten().flatten().map(|e| e.path());
    let mut all: Vec<Backup> = files.filter(|p| p.extension().is_some_and(|e| e == "zip")).filter_map(|p| read(&p).ok()).collect();
    all.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    all
}

fn prune(store: &Path) {
    let all = list(store);
    let (before, normal): (Vec<_>, Vec<_>) = all.into_iter().partition(|b| b.reason == Reason::BeforeRestore);
    for old in normal.into_iter().skip(KEEP).chain(before.into_iter().skip(KEEP_BEFORE_RESTORE)) {
        let _ = fs::remove_file(store.join(old.id));
    }
}

/// Puts the saves of a backup in `targets` (one per folder of the backup, in its order).
/// Everything is unpacked and checked first; on any error the current saves stay as they were.
pub fn restore(file: &Path, targets: &[PathBuf]) -> Result<()> {
    let mut zip = open(file)?;
    let m = manifest(&mut zip)?;
    if m.folders.len() != targets.len() {
        bail!("O backup tem {} pastas e aqui há {}.", m.folders.len(), targets.len());
    }
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let beside = |target: &Path, what: &str| -> Result<PathBuf> {
        let (parent, name) = target.parent().zip(target.file_name()).ok_or_else(|| anyhow!("pasta inválida"))?;
        Ok(parent.join(format!("{}.{what}-{}", name.to_string_lossy(), &tag[..8])))
    };
    let mut plan = vec![];
    for target in targets {
        plan.push((target.clone(), beside(target, "friendo-novo")?, beside(target, "friendo-antigo")?));
    }
    let clean = || {
        for (_, new, _) in &plan {
            let _ = fs::remove_dir_all(new);
        }
    };
    let unpacked = (|| -> Result<()> {
        for (_, new, _) in &plan {
            fs::create_dir_all(new).context("não deu para gravar ao lado da pasta dos saves")?;
        }
        let place = |folder: usize, relative: &str| -> Result<PathBuf> {
            let new = &plan.get(folder).ok_or_else(|| anyhow!("O backup está danificado."))?.1;
            Ok(new.join(safe_relative(relative.split('/')).ok_or_else(|| anyhow!("O backup tem um nome de arquivo não permitido."))?))
        };
        for (folder, relative) in &m.empty {
            fs::create_dir_all(place(*folder, relative)?)?;
        }
        for e in &m.entries {
            let path = place(e.folder, &e.path)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let entry = zip.by_name(&format!("{}/{}", e.folder, e.path)).context("O backup está incompleto.")?;
            let mut out = File::create_new(&path)?;
            let (size, sha256) = copy_hashing(&mut entry.take(e.size + 1), &mut out)?;
            if size != e.size || sha256 != e.sha256 {
                bail!("O backup está danificado. Os saves atuais não foram mexidos.");
            }
            let _ = out.set_modified(UNIX_EPOCH + Duration::from_millis(e.modified.max(0) as u64));
        }
        Ok(())
    })();
    if let Err(e) = unpacked {
        clean();
        return Err(e);
    }
    // Swap; undo everything if one folder cannot be moved.
    let mut done: Vec<(&PathBuf, &PathBuf, bool)> = vec![];
    for (target, new, old) in &plan {
        let had = target.exists();
        let moved = if had { fs::rename(target, old) } else { Ok(()) };
        let swapped = moved.and_then(|()| {
            fs::rename(new, target).inspect_err(|_| {
                if had {
                    let _ = fs::rename(old, target);
                }
            })
        });
        if let Err(e) = swapped {
            for (target, old, had) in done.into_iter().rev() {
                let _ = fs::remove_dir_all(target);
                if had {
                    let _ = fs::rename(old, target);
                }
            }
            clean();
            return Err(anyhow!(e).context("A pasta dos saves está em uso. Feche o jogo e tente de novo. Nada foi trocado"));
        }
        done.push((target, old, had));
    }
    for (_, old, had) in done {
        if had {
            let _ = fs::remove_dir_all(old);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("friendo-backup-{}", uuid::Uuid::new_v4()))
    }
    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    const HEADER: Header = Header { title: "Nave", pc: "PC", reason: Reason::Manual };

    #[test]
    fn backs_up_only_changes_and_restores_exactly_what_was_there() {
        let dir = temp();
        let (store, a, b) = (dir.join("store"), dir.join("a"), dir.join("b"));
        write(a.join("slot/1.sav"), "um");
        write(b.join("config.ini"), "x=1");
        fs::create_dir_all(a.join("vazia")).unwrap();
        let folders = [a.clone(), b.clone()];
        let tokens = || vec!["%APPDATA%\\a".to_string(), "%APPDATA%\\b".to_string()];
        let first = create(&store, &HEADER, &folders, tokens(), None).unwrap().unwrap();
        assert_eq!(first.stats.files, 2);
        assert_eq!(current_hash(&folders).unwrap(), first.hash);
        assert!(create(&store, &HEADER, &folders, tokens(), Some(&first.hash)).unwrap().is_none());
        assert_eq!(fs::read_dir(&store).unwrap().count(), 1, "no leftovers");

        let when = a.join("slot/1.sav").metadata().unwrap().modified().unwrap();
        write(a.join("slot/1.sav"), "dois");
        write(a.join("slot/2.sav"), "novo");
        restore(&store.join(&first.id), &folders).unwrap();
        assert_eq!(fs::read_to_string(a.join("slot/1.sav")).unwrap(), "um");
        assert_eq!(ms(a.join("slot/1.sav").metadata().unwrap().modified().unwrap()), ms(when));
        assert!(!a.join("slot/2.sav").exists());
        assert!(a.join("vazia").is_dir());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3, "nothing left beside the folders");
        // On a PC that never ran the game.
        restore(&store.join(&first.id), &[dir.join("outro/a"), dir.join("outro/b")]).unwrap();
        assert_eq!(fs::read_to_string(dir.join("outro/b/config.ini")).unwrap(), "x=1");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_bad_backup_never_touches_the_saves() {
        let dir = temp();
        let (store, a) = (dir.join("store"), dir.join("a"));
        write(a.join("1.sav"), "um");
        let good = create(&store, &HEADER, std::slice::from_ref(&a), vec!["x".into()], None).unwrap().unwrap();
        write(a.join("1.sav"), "atual");
        let mut m = manifest(&mut open(&store.join(&good.id)).unwrap()).unwrap();
        let mut forge = |name: &str, change: &dyn Fn(&mut Manifest)| {
            change(&mut m);
            let mut zip = zip::ZipWriter::new(File::create(store.join(name)).unwrap());
            let o = SimpleFileOptions::default();
            for e in &m.entries {
                zip.start_file(format!("{}/{}", e.folder, e.path), o).unwrap();
                zip.write_all(b"um").unwrap();
            }
            zip.start_file(MANIFEST, o).unwrap();
            zip.write_all(&serde_json::to_vec(&m).unwrap()).unwrap();
            zip.finish().unwrap();
            restore(&store.join(name), std::slice::from_ref(&a))
        };
        assert!(forge("hash.zip", &|m| m.entries[0].sha256 = "0".into()).is_err());
        assert!(forge("fora.zip", &|m| m.entries[0].path = "../fora.sav".into()).is_err());
        assert!(forge("pasta.zip", &|m| { m.entries[0].path = "1.sav".into(); m.entries[0].folder = 9; }).is_err());
        assert!(restore(&store.join(&good.id), &[a.clone(), dir.join("b")]).is_err());
        assert_eq!(fs::read_to_string(a.join("1.sav")).unwrap(), "atual");
        assert!(!dir.join("fora.sav").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_the_last_ones_and_never_backs_up_nothing() {
        let dir = temp();
        let (store, a) = (dir.join("store"), dir.join("a"));
        fs::create_dir_all(&a).unwrap();
        assert!(create(&store, &HEADER, std::slice::from_ref(&a), vec!["x".into()], None).is_err());
        for n in 0..8 {
            write(a.join("1.sav"), &n.to_string());
            let reason = if n < 1 { Reason::BeforeRestore } else { Reason::Auto };
            create(&store, &Header { reason, ..HEADER }, std::slice::from_ref(&a), vec!["x".into()], None).unwrap();
        }
        let left = list(&store);
        assert_eq!(left.iter().filter(|b| b.reason == Reason::Auto).count(), KEEP);
        assert_eq!(left.len(), KEEP + 1);
        assert_eq!(left[0].hash, current_hash(&[a]).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn empty_folder_changes_affect_snapshot_hash() {
        let dir = temp();
        let (store, a) = (dir.join("store"), dir.join("a"));
        write(a.join("1.sav"), "um");
        fs::create_dir_all(a.join("vazia")).unwrap();
        let first = create(&store, &HEADER, std::slice::from_ref(&a), vec!["x".into()], None).unwrap().unwrap();
        assert_eq!(current_hash(std::slice::from_ref(&a)).unwrap(), first.hash);

        fs::remove_dir(a.join("vazia")).unwrap();
        assert_ne!(current_hash(std::slice::from_ref(&a)).unwrap(), first.hash);
        let second = create(&store, &HEADER, std::slice::from_ref(&a), vec!["x".into()], Some(&first.hash)).unwrap();
        assert!(second.is_some(), "removing an empty folder must trigger a new snapshot");
        fs::remove_dir_all(dir).unwrap();
    }
}
