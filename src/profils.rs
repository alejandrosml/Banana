//! Persistent profiles and charts. Read, merge and replace the entire INI under one lock.
use crate::legacy::{decode, encode, player_key, Progress, Rank, Record};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Name,
    Password,
    Exists,
    Missing,
    Damaged,
    Storage,
}
impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::Storage
    }
}
#[derive(Clone, Debug)]
pub struct Player {
    pub name: String,
    key: [u8; 25],
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Preferences {
    pub single: bool,
    pub sound: bool,
    pub enhanced: bool,
    pub easy: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    path: PathBuf,
}
#[derive(Clone, Copy)]
pub enum Setting { Graphics, Sound, Step, Easy }
impl Setting {
    fn name(self) -> &'static str {
        match self {
            Self::Graphics => "enhancedgraphics",
            Self::Sound => "beep",
            Self::Step => "singlestep",
            Self::Easy => "easymouse",
        }
    }
    fn apply(self, prefs: &mut Preferences, value: bool) {
        match self {
            Self::Graphics => prefs.enhanced = value,
            Self::Sound => prefs.sound = value,
            Self::Step => prefs.single = value,
            Self::Easy => prefs.easy = value,
        }
    }
}
#[derive(Clone)]
struct Change { store: Store, setting: Setting, enabled: bool }

/// Chaque requête conserve le fichier actif au moment du clic. Les écritures
/// successives d'un même fichier partagent une seule transaction verrouillée.
pub struct OptionsWriter {
    input: Option<std::sync::mpsc::Sender<Change>>,
    results: std::sync::mpsc::Receiver<(usize, Result<(), Failure>)>,
    worker: Option<std::thread::JoinHandle<()>>,
    pending: std::collections::VecDeque<Change>,
}
impl OptionsWriter {
    pub fn new() -> io::Result<Self> {
        let (input, requests) = std::sync::mpsc::channel::<Change>();
        let (result, results) = std::sync::mpsc::channel();
        let worker = std::thread::Builder::new().name("Banana-préférences".into()).spawn(move || {
            let mut queue = Vec::new();
            while let Ok(first) = requests.recv() {
                queue.clear();
                queue.push(first);
                queue.extend(requests.try_iter());
                for batch in queue.chunk_by(|a, b| a.store == b.store) {
                    let saved = batch[0].store.update(|ini| {
                        for change in batch {
                            ini.set(change.setting.name(), Some(u8::from(change.enabled).to_string()));
                        }
                        Ok(())
                    });
                    if result.send((batch.len(), saved)).is_err() { return; }
                }
            }
        })?;
        Ok(Self { input: Some(input), results, worker: Some(worker), pending: Default::default() })
    }
    pub fn save(&mut self, store: &Store, setting: Setting, enabled: bool) -> Result<(), Failure> {
        let change = Change { store: store.clone(), setting, enabled };
        self.input.as_ref().ok_or(Failure::Storage)?.send(change.clone()).map_err(|_| Failure::Storage)?;
        self.pending.push_back(change);
        Ok(())
    }
    /// Une réimportation immédiate voit les clics de cette session, y compris
    /// quand un autre programme détient encore le verrou du fichier.
    pub fn options(&self, store: &Store) -> Result<Preferences, Failure> {
        let mut prefs = store.options()?;
        for change in &self.pending {
            if change.store == *store { change.setting.apply(&mut prefs, change.enabled); }
        }
        Ok(prefs)
    }
    pub fn busy(&self) -> bool { !self.pending.is_empty() }
    pub fn complete(&mut self, wait: bool) -> Result<(), Failure> {
        use std::sync::mpsc::TryRecvError;
        let mut status = Ok(());
        while !self.pending.is_empty() {
            let result = if wait { self.results.recv().map_err(|_| TryRecvError::Disconnected) }
                         else { self.results.try_recv() };
            match result {
                Ok((count, outcome)) => { self.pending.drain(..count); status = status.and(outcome); }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => { self.pending.clear(); return Err(Failure::Storage); }
            }
        }
        status
    }
}
impl Drop for OptionsWriter {
    fn drop(&mut self) {
        self.input.take();
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

#[derive(Default)]
struct Ini {
    lines: Vec<String>,
    section: String,
}
fn same_key(left: &str, right: &str) -> bool {
    if left.is_ascii() && right.is_ascii() {
        left.eq_ignore_ascii_case(right)
    } else {
        left.chars().flat_map(char::to_lowercase).eq(right.chars().flat_map(char::to_lowercase))
    }
}
impl Ini {
    fn from(path: &Path) -> Result<Self, Failure> {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e.into()),
        };
        let lines: Vec<String> = decode(&bytes).lines().map(str::to_owned).collect();
        let german = path
            .file_stem()
            .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case("banania"));
        let expected = if german {
            "ra banania 1.00"
        } else {
            "ra banana 1.00"
        };
        let actual = lines
            .iter()
            .filter_map(|line| Self::section_name(line))
            .find(|x| x.eq_ignore_ascii_case(expected))
            .or_else(|| {
                lines
                    .iter()
                    .filter_map(|line| Self::section_name(line))
                    .find(|x| {
                        ["ra banana 1.00", "ra banania 1.00"]
                            .iter()
                            .any(|a| x.eq_ignore_ascii_case(a))
                    })
            });
        Ok(Self {
            section: actual.unwrap_or(expected).to_owned(),
            lines,
        })
    }
    fn section_name(line: &str) -> Option<&str> {
        line.trim()
            .strip_prefix('[')?
            .strip_suffix(']')
            .map(str::trim)
    }
    fn range(&self) -> Option<std::ops::Range<usize>> {
        let start = 1 + self.lines.iter().position(|l| {
            Self::section_name(l).is_some_and(|s| s.eq_ignore_ascii_case(&self.section))
        })?;
        let count = self.lines[start..]
            .iter()
            .take_while(|l| Self::section_name(l).is_none())
            .count();
        Some(start..start + count)
    }
    fn pairs(&self) -> impl Iterator<Item = (usize, &str, &str)> {
        self.range().into_iter().flatten().filter_map(|i| {
            let (k, v) = self.lines[i].split_once('=')?;
            Some((i, k.trim(), v))
        })
    }
    fn entry(&self, key: &str) -> Option<(usize, &str, &str)> {
        self.pairs()
            .find(|(_, k, _)| same_key(k, key))
    }
    fn named_fields(&self, prefix: &'static str) -> impl Iterator<Item = (usize, &str, &str)> {
        self.pairs().filter_map(move |(i, key, value)| {
            let (field, name) = key.split_at_checked(prefix.len())?;
            field.eq_ignore_ascii_case(prefix).then_some((i, name, value))
        })
    }
    fn exact_field(&self, prefix: &'static str, name: &str) -> Option<(usize, &str, &str)> {
        self.named_fields(prefix).find(|(_, spelling, _)| *spelling == name)
    }
    fn steps_field(&self, name: &str) -> Option<(usize, &str, &str)> {
        self.exact_field("rust-steps ", name).or_else(|| {
            // Une extension d'une autre casse appartient à ce joueur uniquement
            // si son nom ne désigne qu'une seule fiche dans la section.
            if self.named_fields("player ").any(|(_, other, _)| other != name && same_key(other, name)) {
                return None;
            }
            self.named_fields("rust-steps ").find(|(_, other, _)| same_key(other, name))
        })
    }
    fn get(&self, key: &str) -> Option<&str> {
        self.entry(key).map(|(_, _, v)| v)
    }
    fn set(&mut self, key: &str, value: Option<String>) {
        self.set_at(self.entry(key).map(|row| row.0), key, value);
    }
    fn set_at(&mut self, index: Option<usize>, key: &str, value: Option<String>) {
        if let Some(i) = index {
            if let Some(v) = value {
                self.lines[i] = format!("{key}={v}");
            } else {
                self.lines.remove(i);
            }
            return;
        }
        if let Some(v) = value {
            let pos = if let Some(r) = self.range() {
                r.end
            } else {
                if !self.lines.is_empty() {
                    self.lines.push(String::new());
                }
                self.lines.push(format!("[{}]", self.section));
                self.lines.len()
            };
            self.lines.insert(pos, format!("{key}={v}"));
        }
    }
    fn charts(&self) -> Vec<Rank> {
        let mut rows: Vec<_> = (0..10)
            .filter_map(|index| {
                let encoded = encode(self.get(&format!("chart{index}"))?)?;
                let mut row = Rank::unpack(index + 1, &encoded)?;
                if row.steps == Rank::WIN16_MAX_STEPS
                    && let Some((checksum, total)) = self
                        .get(&format!("rust-chart{index}"))
                        .and_then(|v| v.split_once(' '))
                    && checksum.as_bytes() == &encoded[..9]
                    && let Ok(steps) = total.parse::<u64>()
                    && (Rank::WIN16_MAX_STEPS + 1..=50 * u64::from(u32::MAX)).contains(&steps)
                {
                    row.steps = steps;
                }
                Some(row)
            })
            .collect();
        rows.sort_by_key(|r| (std::cmp::Reverse(r.floors), r.steps));
        let mut best: Vec<Rank> = Vec::new();
        for row in rows {
            if !best.iter().any(|other| same_key(&other.name, &row.name)) {
                best.push(row);
            }
        }
        best
    }
    fn set_rank(&mut self, index: usize, rank: Option<&Rank>) {
        let bytes = rank.map(|r| r.pack(index as u8 + 1));
        self.set(&format!("chart{index}"), bytes.as_deref().map(decode));
        let extended = rank
            .zip(bytes.as_deref())
            .filter(|(r, _)| r.steps > Rank::WIN16_MAX_STEPS)
            .map(|(r, b)| format!("{} {}", decode(&b[..9]), r.steps));
        self.set(&format!("rust-chart{index}"), extended);
    }
    fn player(&self, name: &str) -> Result<(String, Record), Failure> {
        let (_, actual, text) = if let Some(row) = self.exact_field("player ", name) {
            row
        } else {
            let mut matching = self.named_fields("player ").filter(|(_, other, _)| same_key(other, name));
            let row = matching.next().ok_or(Failure::Missing)?;
            if matching.next().is_some() {
                return Err(Failure::Name);
            }
            row
        };
        let raw = encode(text).ok_or(Failure::Damaged)?;
        let mut row = Record::unpack(&encode(actual).ok_or(Failure::Damaged)?, &raw)
            .ok_or(Failure::Damaged)?;
        // Win16 stores five columns per floor. Keep longer modern records across restarts,
        // applying the extension only to the exact legacy record from which it was written.
        if let Some((check, payload)) = self
            .steps_field(actual)
            .and_then(|(_, _, v)| v.split_once(' '))
            && check.as_bytes() == &raw[..9]
        {
            for pair in payload.split(',') {
                if let Some((i, n)) = pair
                    .split_once(':')
                    .and_then(|(i, n)| Some((i.parse::<usize>().ok()?, n.parse::<u32>().ok()?)))
                    && i < 50
                    && n > 99999
                    && n.to_string()[..5] == row.progress.best[i].to_string()
                {
                    row.progress.best[i] = n;
                }
            }
        }
        Ok((actual.to_owned(), row))
    }
}
fn name_bytes(name: &str) -> Result<Vec<u8>, Failure> {
    let b = encode(name).ok_or(Failure::Name)?;
    if !(1..=24).contains(&b.len())
        || name != name.trim()
        || name.contains('=')
        || name.chars().any(char::is_control)
    {
        Err(Failure::Name)
    } else {
        Ok(b)
    }
}
fn password_bytes(pass: &str) -> Result<Vec<u8>, Failure> {
    encode(pass)
        .filter(|v| v.len() <= 24 && !pass.chars().any(char::is_control))
        .ok_or(Failure::Password)
}
impl Store {
    pub fn path(path: PathBuf) -> Self {
        Self { path }
    }
    pub fn directory(dir: &Path) -> Self {
        let first = dir.join("banana.ini");
        let second = dir.join("banania.ini");
        if first.is_file() {
            return Self::path(first);
        }
        if second.is_file() {
            return Self::path(second);
        }
        let mut similar: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
                        s.eq_ignore_ascii_case("banana.ini")
                            || s.eq_ignore_ascii_case("banania.ini")
                    })
            })
            .collect();
        similar.sort();
        Self::path(similar.into_iter().next().unwrap_or(first))
    }
    fn lock_for_update(&self) -> io::Result<fs::File> {
        let path = self.path.with_extension("ini.lock");
        let mut open = OpenOptions::new();
        open.create(true).truncate(false).read(true).write(true);
        #[cfg(not(windows))]
        let lock = open.open(&path)?;
        #[cfg(windows)]
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            // Deny simultaneous writer handles, including on volumes which
            // don't enforce byte-range locks. Keep the range lock for older clients.
            const FILE_SHARE_READ: u32 = 1;
            const ERROR_SHARING_VIOLATION: i32 = 32;
            open.share_mode(FILE_SHARE_READ);
            loop {
                match open.open(&path) {
                    Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    result => break result?,
                }
            }
        };
        lock.lock()?;
        Ok(lock)
    }

    fn update<T>(&self, change: impl FnOnce(&mut Ini) -> Result<T, Failure>) -> Result<T, Failure> {
        let _lock = self.lock_for_update()?;
        let mut ini = Ini::from(&self.path)?;
        let changed = change(&mut ini)?;
        let mut data = ini.lines.join("\r\n");
        data.push_str("\r\n");
        let out = encode(&data).ok_or(Failure::Damaged)?;
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut attempt = 0u64;
        let (temp, mut f) = loop {
            let temp = self
                .path
                .with_extension(format!("ini.{}.{attempt}.tmp", std::process::id()));
            match options.open(&temp) {
                Ok(f) => break (temp, f),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
                Err(e) => return Err(e.into()),
            }
        };
        let result = (|| -> io::Result<()> {
            if let Ok(meta) = fs::metadata(&self.path) {
                f.set_permissions(meta.permissions())?;
            }
            f.write_all(&out)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&temp, &self.path)?;
            Ok(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(temp);
            return Err(e.into());
        }
        Ok(changed)
    }
    pub fn options(&self) -> Result<Preferences, Failure> {
        let ini = Ini::from(&self.path)?;
        let flag = |k, default| {
            ini.get(k)
                .and_then(|v| v.trim().parse::<i32>().ok())
                .map_or(default, |v| v != 0)
        };
        Ok(Preferences {
            single: flag("singlestep", false),
            sound: flag("beep", true),
            enhanced: flag("enhancedgraphics", true),
            easy: flag("easymouse", false),
        })
    }
    pub fn ranks(&self) -> Result<Vec<Rank>, Failure> {
        Ok(Ini::from(&self.path)?.charts())
    }
    pub fn names(&self) -> Result<Vec<String>, Failure> {
        let ini = Ini::from(&self.path)?;
        let mut list: Vec<_> = ini
            .named_fields("player ")
            .filter(|(_, name, _)| name_bytes(name).is_ok())
            .map(|(_, name, _)| name.to_owned())
            .collect();
        list.sort_by_key(|s| s.to_lowercase());
        Ok(list)
    }
    pub fn load(&self, name: &str, pass: &str) -> Result<(Player, Progress), Failure> {
        name_bytes(name)?;
        let (canonical, rec) = Ini::from(&self.path)?.player(name)?;
        let key = player_key(&name_bytes(&canonical)?, &password_bytes(pass)?);
        if key != rec.key {
            return Err(Failure::Password);
        }
        Ok((
            Player {
                name: canonical,
                key,
            },
            rec.progress,
        ))
    }
    pub fn create(&self, name: &str, pass: &str, progress: &Progress) -> Result<Player, Failure> {
        let name = name.trim();
        let bytes = name_bytes(name)?;
        let key = player_key(&bytes, &password_bytes(pass)?);
        let player = Player {
            name: name.into(),
            key,
        };
        self.write(&player, progress, None, true)?;
        Ok(player)
    }
    pub fn save(&self, player: &Player, progress: &Progress) -> Result<Progress, Failure> {
        self.write(player, progress, None, false)
    }
    pub fn change_password(
        &self,
        player: &Player,
        old: &str,
        new: &str,
        progress: &Progress,
    ) -> Result<(Player, Progress), Failure> {
        let name = name_bytes(&player.name)?;
        if player_key(&name, &password_bytes(old)?) != player.key {
            return Err(Failure::Password);
        }
        let key = player_key(&name, &password_bytes(new)?);
        let progress = self.write(player, progress, Some(key), false)?;
        Ok((
            Player {
                name: player.name.clone(),
                key,
            },
            progress,
        ))
    }
    fn write(
        &self,
        player: &Player,
        progress: &Progress,
        new_key: Option<[u8; 25]>,
        create: bool,
    ) -> Result<Progress, Failure> {
        self.update(|ini| {
            let name = &player.name;
            let key = format!("player {name}");
            let mut merged = progress.clone();
            if create {
                if ini.entry(&key).is_some() {
                    return Err(Failure::Exists);
                }
            } else {
                let (canonical, previous) = ini.player(name)?;
                if canonical != *name {
                    return Err(Failure::Missing);
                }
                if previous.key != player.key {
                    return Err(Failure::Password);
                }
                merged.merge(&previous.progress);
            }
            let rec = Record {
                key: new_key.unwrap_or(player.key),
                progress: merged.clone(),
            };
            let output = rec.pack(&name_bytes(name)?);
            let profile_index = ini.exact_field("player ", name).map(|row| row.0);
            ini.set_at(profile_index, &key, Some(decode(&output)));
            let big: Vec<_> = merged
                .best
                .iter()
                .enumerate()
                .filter(|(_, n)| **n > 99999)
                .map(|(i, n)| format!("{i}:{n}"))
                .collect();
            let steps_index = ini.steps_field(name).map(|row| row.0);
            ini.set_at(steps_index,
                &format!("rust-steps {name}"),
                (!big.is_empty()).then(|| format!("{} {}", decode(&output[..9]), big.join(","))),
            );
            let (floors, steps) = merged.score();
            let mut ranks = ini.charts();
            if floors > 0 {
                let best = ranks
                    .iter()
                    .find(|r| same_key(&r.name, name))
                    .map(|r| (std::cmp::Reverse(r.floors), r.steps));
                if best.is_none_or(|previous| (std::cmp::Reverse(floors), steps) <= previous) {
                    ranks.retain(|r| !same_key(&r.name, name));
                    ranks.push(Rank {
                        name: name.clone(),
                        floors,
                        steps,
                    });
                    ranks.sort_by_key(|r| (std::cmp::Reverse(r.floors), r.steps));
                }
            }
            for i in 0..10 {
                ini.set_rank(i, ranks.get(i));
            }
            Ok(merged)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "banana-ini-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn les_fiches_importees_de_casses_distinctes_restent_independantes() {
        let d = Temp::new();
        let store = Store::directory(&d.0);
        let mut initial_a = Progress::default();
        initial_a.clear(1, 345_678);
        let mut initial_b = Progress::default();
        initial_b.clear(1, 234_567);
        let autre = Store::path(d.0.join("autre.ini"));
        store.create("Chloé", "alpha", &initial_a).unwrap();
        autre.create("CHLOÉ", "beta", &initial_b).unwrap();
        let lignes_b = decode(&fs::read(&autre.path).unwrap());
        let mut importe = decode(&fs::read(&store.path).unwrap());
        for line in lignes_b.lines().filter(|l| l.starts_with("player ") || l.starts_with("rust-steps ")) {
            importe.push_str(line);
            importe.push_str("\r\n");
        }
        fs::write(&store.path, encode(&importe).unwrap()).unwrap();

        assert_eq!(store.names().unwrap().len(), 2);
        assert!(matches!(store.create("chLoÉ", "", &initial_a), Err(Failure::Exists)));
        assert!(matches!(store.load("chloé", "beta"), Err(Failure::Name)));
        assert!(matches!(store.load("CHLOÉ", "alpha"), Err(Failure::Password)));
        let (b, mut progress) = store.load("CHLOÉ", "beta").unwrap();
        assert_eq!(progress, initial_b);
        assert_eq!(store.load("Chloé", "alpha").unwrap().1, initial_a);
        assert_eq!(decode(&fs::read(&store.path).unwrap()), importe);
        let lignes_a: Vec<_> = importe.lines().filter(|l| l.starts_with("player Chloé=") || l.starts_with("rust-steps Chloé=")).collect();

        progress.clear(1, 120_234);
        store.save(&b, &progress).unwrap();
        assert_eq!(store.load("CHLOÉ", "beta").unwrap().1, progress);
        assert!(matches!(store.change_password(&b, "alpha", "neuf", &progress), Err(Failure::Password)));
        let (nouveau, _) = store.change_password(&b, "beta", "neuf", &progress).unwrap();
        assert!(matches!(store.load("CHLOÉ", "beta"), Err(Failure::Password)));
        assert!(matches!(store.save(&b, &progress), Err(Failure::Password)));
        progress.clear(1, 15);
        store.save(&nouveau, &progress).unwrap();
        assert_eq!(store.load("CHLOÉ", "neuf").unwrap().1, progress);
        assert_eq!(store.load("Chloé", "alpha").unwrap().1, initial_a);
        let ecrit = decode(&fs::read(&store.path).unwrap());
        assert!(lignes_a.iter().all(|l| ecrit.lines().any(|line| line == *l)));
        assert!(!ecrit.contains("rust-steps CHLOÉ="));

        let mut damaged = ecrit.lines().map(str::to_owned).collect::<Vec<_>>();
        let ligne_a = damaged.iter_mut().find(|line| line.starts_with("player Chloé=")).unwrap();
        ligne_a.pop();
        fs::write(&store.path, encode(&damaged.join("\r\n")).unwrap()).unwrap();
        assert!(matches!(store.load("Chloé", "alpha"), Err(Failure::Damaged)));
        assert_eq!(store.load("CHLOÉ", "neuf").unwrap().1, progress);
    }

    #[test]
    fn les_rangs_importes_sont_tries_et_dedoublonnes_avant_de_ceder_une_place() {
        let d = Temp::new();
        let store = Store::directory(&d.0);
        store.update(|ini| {
            for i in 0..10 {
                let name = match i { 0 => "CHLOÉ".to_owned(), 1 => "Chloé".to_owned(), _ => format!("P{i}") };
                let steps = if i == 0 { 12 } else { 10 * i as u64 };
                ini.set_rank(i, Some(&Rank { name, floors: 1, steps }));
            }
            Ok(())
        }).unwrap();
        let avant = fs::read(&store.path).unwrap();
        let ranks = store.ranks().unwrap();
        assert_eq!(ranks.len(), 9);
        assert_eq!((&*ranks[0].name, ranks[0].steps), ("Chloé", 10));
        assert_eq!(fs::read(&store.path).unwrap(), avant);
        let mut p = Progress::default();
        p.clear(1, 35);
        store.create("Nouvelle", "", &p).unwrap();
        let ranks = store.ranks().unwrap();
        assert_eq!(ranks.len(), 10);
        assert_eq!((&*ranks[9].name, ranks[9].steps), ("P9", 90));
    }
    #[test]
    fn le_classement_importe_reconnait_la_casse_des_accents() {
        let d = Temp::new();
        let store = Store::directory(&d.0);
        let mut p = Progress::default();
        let joueur = store.create("Chloé", "", &p).unwrap();
        p.clear(1, 23);
        store.update(|ini| {
            ini.set_rank(0, Some(&Rank { name:"CHLOÉ".into(), floors:1, steps:30 }));
            Ok(())
        }).unwrap();
        store.save(&joueur, &p).unwrap();
        let ranks = store.ranks().unwrap();
        assert_eq!(ranks.iter().map(|r| (r.name.as_str(),r.steps)).collect::<Vec<_>>(), [("Chloé",23)]);
        store.update(|ini| {
            ini.set_rank(1, Some(&Rank { name:"CHLOÉ".into(), floors:2, steps:42 }));
            Ok(())
        }).unwrap();
        store.save(&joueur, &p).unwrap();
        let ranks = store.ranks().unwrap();
        assert_eq!(ranks.iter().map(|r| (r.name.as_str(),r.steps)).collect::<Vec<_>>(), [("CHLOÉ",42)]);
    }
    #[test]
    fn les_clics_graphiques_accumules_evitent_une_ecriture_par_clic() {
        let d = Temp::new();
        let store = Store::directory(&d.0);
        let lock = OpenOptions::new().create(true).truncate(false).write(true)
            .open(store.path.with_extension("ini.lock")).unwrap();
        lock.lock().unwrap();
        let mut writer = OptionsWriter::new().unwrap();
        for i in 0..64 {
            writer.save(&store, Setting::Graphics, i % 2 == 0).unwrap();
        }
        writer.input.take();
        drop(lock);
        writer.worker.take().unwrap().join().unwrap();
        let resultats: Vec<_> = writer.results.try_iter().collect();
        let ecritures = resultats.len();
        assert_eq!(resultats.iter().map(|(n,_)| n).sum::<usize>(), 64);
        assert!(resultats.iter().all(|(_,r)| r.is_ok()));
        println!("{ecritures} écriture(s) pour 64 clics accumulés");
        assert!(ecritures <= 2, "{ecritures} écritures pour 64 clics accumulés");
        assert!(!store.options().unwrap().enhanced);
    }
    #[test]
    fn lit_les_deux_editions_et_preserve_les_autres_sections() {
        for (filename, section) in [
            ("banana.ini", "ra banana 1.00"),
            ("banania.ini", "ra banania 1.00"),
        ] {
            let d = Temp::new();
            let path = d.0.join(filename);
            let reference = include_str!("../analyse/profils-win16.tsv")
                .lines()
                .nth(2)
                .unwrap()
                .split('\t')
                .collect::<Vec<_>>();
            let original=format!("[Autre]\r\nValeur=été\r\n[{section}]\r\n; commentaire\r\nsinglestep=1\r\nbeep=0\r\nplayer Chloé={}\r\nchart5={}  3    1422Chloé\r\n[Après]\r\ninconnu=oui\r\n",reference[5],reference[6]);
            fs::write(&path, encode(&original).unwrap()).unwrap();
            let store = Store::directory(&d.0);
            assert_eq!(
                store.options(),
                Ok(Preferences {
                    single: true,
                    sound: false,
                    enhanced: true,
                    easy: false
                })
            );
            assert_eq!(store.names().unwrap(), ["Chloé"]);
            assert_eq!(store.load("chloé", "faux").unwrap_err(), Failure::Password);
            let (player, mut progress) = store.load("chloé", "été").unwrap();
            assert_eq!(progress.score(), (3, 1422));
            assert_eq!(store.ranks().unwrap()[0].name, "Chloé");
            assert!(progress.clear(4, 86));
            store.save(&player, &progress).unwrap();
            let input = decode(&fs::read(&path).unwrap());
            assert!(
                input.contains("[Autre]\r\nValeur=été\r\n")
                    && input.contains("; commentaire")
                    && input.contains("[Après]\r\ninconnu=oui")
            );
            assert_eq!(store.load("Chloé", "été").unwrap().1.reached, 5);
            assert_eq!(store.ranks().unwrap()[0].steps, 1508);
            assert_eq!(
                store.create("Chloé", "x", &progress).unwrap_err(),
                Failure::Exists
            );
            let (changed, _) = store
                .change_password(&player, "été", "nouveau", &progress)
                .unwrap();
            assert_eq!(
                store.save(&player, &progress).unwrap_err(),
                Failure::Password
            );
            assert!(store.load("Chloé", "nouveau").is_ok());
            assert_eq!(changed.name, "Chloé");
        }
    }
    #[test]
    fn dix_meilleurs_et_fusions_concurrentes() {
        let d = Temp::new();
        let store = Store::directory(&d.0);
        for i in 0..12 {
            let mut p = Progress::default();
            p.clear(1, 100 - i);
            store.create(&format!("J{i}"), "", &p).unwrap();
        }
        let ranks = store.ranks().unwrap();
        assert_eq!(ranks.len(), 10);
        assert_eq!(ranks[0].name, "J11");
        assert_eq!(ranks[9].name, "J2");
        let (p, a) = store.load("J2", "").unwrap();
        let mut b = a.clone();
        b.clear(1, 49);
        let mut c = a;
        c.clear(2, 89);
        std::thread::scope(|s| {
            s.spawn(|| store.save(&p, &b).unwrap());
            s.spawn(|| store.save(&p, &c).unwrap());
        });
        let (_, merged) = store.load("J2", "").unwrap();
        assert_eq!(merged.score(), (2, 138));
        assert_eq!(store.ranks().unwrap()[0].name, "J2");
    }
    #[test]
    fn les_pas_au_dela_des_colonnes_win16_survivent_a_la_reouverture() {
        let d = Temp::new();
        let store = Store::directory(&d.0);
        let mut p = Progress::default();
        p.clear(1, u32::MAX);
        p.clear(2, 1_000_000);
        let expected = u64::from(u32::MAX) + 1_000_000;
        store.create("Ada", "", &p).unwrap();
        assert_eq!(store.load("Ada", "").unwrap().1, p);
        assert_eq!(store.ranks().unwrap()[0].steps, expected);
        let ini = Ini::from(&store.path).unwrap();
        let raw = encode(ini.get("chart0").unwrap()).unwrap();
        assert_eq!(Rank::unpack(1, &raw).unwrap().steps, Rank::WIN16_MAX_STEPS);
        let raw = encode(ini.get("player Ada").unwrap()).unwrap();
        assert_eq!(
            Record::unpack(b"Ada", &raw).unwrap().progress.best[..2],
            [42949, 10000]
        );
    }
    #[test]
    fn un_fichier_endommage_ne_remplace_pas_un_joueur() {
        let d = Temp::new();
        let store = Store::directory(&d.0);
        fs::write(&store.path, b"[ra banana 1.00]\r\nplayer Test=corrompu\r\n").unwrap();
        let old = fs::read(&store.path).unwrap();
        assert_eq!(store.load("Test", "").unwrap_err(), Failure::Damaged);
        assert_eq!(
            store.create("Test", "x", &Progress::default()).unwrap_err(),
            Failure::Exists
        );
        assert_eq!(fs::read(store.path).unwrap(), old);
    }

    /// Des milliers de variantes abîmées du fichier des joueurs : octets changés, lignes
    /// perdues, doublées ou démesurées, fichier tronqué. Le jeu lit, charge et enregistre sans
    /// jamais planter ; une fiche illisible n’est qu’une erreur.
    #[test]
    fn aucun_fichier_abime_ne_fait_planter_le_jeu() {
        let d = Temp::new();
        let store = Store::directory(&d.0);
        let mut progress = Progress::default();
        for (level, steps) in [(1, 42), (2, 345_678), (3, 99_999_999), (4, 123_456_789)] {
            progress.clear(level, steps);
        }
        let alice = store.create("Alice", "", &progress).unwrap();
        store.create("Ève", "secret", &progress).unwrap();
        store.save(&alice, &progress).unwrap();
        let mut seed = fs::read(&store.path).unwrap();
        seed.extend_from_slice(b"beep=1\r\nsinglestep=0\r\nenhancedgraphics=1\r\neasymouse=1\r\n");
        let text = decode(&seed);
        assert!(text.contains("player Alice=") && text.contains("chart0="), "{text}");
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound.max(1) as u64) as usize
        };
        const NOTABLE: &[u8] = b"=[] \r\n:,0123456789-\x00\xff\xe9";
        // `FICHIERS=30000` en essaie davantage ; par défaut, la suite de tests reste rapide.
        let variants = std::env::var("FICHIERS").ok().and_then(|v| v.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 200 } else { 3_000 });
        for variant in 0..variants {
            let mut bytes = seed.clone();
            for _ in 0..1 + next(6) {
                let at = next(bytes.len() + 1);
                match next(7) {
                    0 if !bytes.is_empty() => {
                        let i = at.min(bytes.len() - 1);
                        bytes[i] = NOTABLE[next(NOTABLE.len())];
                    }
                    1 => bytes.insert(at, next(256) as u8),
                    2 => bytes.truncate(at),
                    3 => {
                        let end = (at + next(80)).min(bytes.len());
                        bytes.drain(at..end);
                    }
                    4 => {
                        let end = (at + next(120)).min(bytes.len());
                        let copy = bytes[at..end].to_vec();
                        bytes.splice(at..at, copy);
                    }
                    5 => bytes.splice(at..at, std::iter::repeat_n(b'9', 1 + next(5_000))).for_each(drop),
                    _ => bytes.splice(at..at, b"\r\nplayer Alice=".iter().copied()).for_each(drop),
                }
            }
            fs::write(&store.path, &bytes).unwrap();
            let survived = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = store.options();
                let _ = store.ranks();
                let names = store.names().unwrap_or_default();
                for name in names.iter().map(String::as_str).chain(["Alice", "Ève", "Zoé"]) {
                    for pass in ["", "secret"] {
                        if let Ok((player, mut loaded)) = store.load(name, pass) {
                            loaded.clear(5, 77);
                            let _ = store.save(&player, &loaded);
                        }
                    }
                }
                let _ = store.save(&alice, &progress);
                let _ = store.create("Zoé", "", &progress);
                let _ = store.ranks();
            }));
            assert!(survived.is_ok(), "variante {variant} : plantage");
        }
    }
}
