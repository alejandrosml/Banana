//! Byte format used by the French and German Windows 3.x releases (Code5).
use banana_fr::borland_random;

const BASE: u32 = 0x008a_bb77;
const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];
pub fn decode(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if (0x80..0xa0).contains(&b) {
                CP1252[(b - 0x80) as usize]
            } else {
                char::from(b)
            }
        })
        .collect()
}
pub fn encode(text: &str) -> Option<Vec<u8>> {
    text.chars()
        .map(|ch| {
            if let Some(i) = CP1252.iter().position(|&x| x == ch) {
                Some(0x80 + i as u8)
            } else {
                u8::try_from(u32::from(ch))
                    .ok()
                    .filter(|b| !(0x80..0xa0).contains(b))
            }
        })
        .collect()
}
/// Combinaisons Unicode dont la forme composée tient dans un octet Windows-1252.
pub fn compose_accent(base: char, accent: char) -> Option<char> {
    let (bases, letters) = match accent {
        '\u{0300}' => ("AEIOUaeiou", "ÀÈÌÒÙàèìòù"),
        '\u{0301}' => ("AEIOUYaeiouy", "ÁÉÍÓÚÝáéíóúý"),
        '\u{0302}' => ("AEIOUaeiou", "ÂÊÎÔÛâêîôû"),
        '\u{0303}' => ("ANOano", "ÃÑÕãñõ"),
        '\u{0308}' => ("AEIOUYaeiouy", "ÄËÏÖÜŸäëïöüÿ"),
        '\u{030a}' => ("Aa", "Åå"),
        '\u{030c}' => ("SZsz", "ŠŽšž"),
        '\u{0327}' => ("Cc", "Çç"),
        _ => return None,
    };
    bases.chars().zip(letters.chars()).find_map(|(plain, composed)| {
        (plain == base).then_some(composed)
    })
}
struct Letters<const N: usize> {
    seed: u32,
    buckets: [u32; N],
}
impl<const N: usize> Letters<N> {
    fn new(mut seed: u32, bound: u32) -> Self {
        let buckets = std::array::from_fn(|_| borland_random(&mut seed, bound));
        Self { seed, buckets }
    }
    fn random(&mut self, bound: u32) -> u32 {
        borland_random(&mut self.seed, bound)
    }
    fn add(&mut self, value: u32, repeat: usize) {
        for _ in 0..repeat {
            let i = self.random(N as u32) as usize;
            self.buckets[i] += value;
        }
    }
    fn bytes(mut self, data: &[u8], repeat: usize) -> Self {
        for &b in data {
            self.add(u32::from(b), repeat);
        }
        self
    }
    fn finish(self) -> [u8; N] {
        self.buckets.map(|v| b'a' + (v % 26) as u8)
    }
}
pub fn player_key(name: &[u8], password: &[u8]) -> [u8; 25] {
    Letters::new(BASE + (name.len() + password.len()) as u32, 271)
        .bytes(name, 9)
        .bytes(password, 3)
        .finish()
}
fn record_check(name: &[u8], body: &[u8]) -> [u8; 9] {
    Letters::new(BASE + (name.len() + body.len() + 9) as u32, 271)
        .bytes(body, 3)
        .bytes(name, 3)
        .finish()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub reached: u8,
    pub best: [u32; 50],
}
impl Default for Progress {
    fn default() -> Self {
        Self {
            reached: 1,
            best: [0; 50],
        }
    }
}
impl Progress {
    pub fn clear(&mut self, level: u8, steps: u32) -> bool {
        if !(1..=self.reached).contains(&level) || steps == 0 {
            return false;
        }
        let best = &mut self.best[usize::from(level - 1)];
        let improved = *best == 0 || steps < *best;
        if improved {
            *best = steps;
        }
        self.reached = self.reached.max((level + 1).min(50));
        improved
    }
    pub fn merge(&mut self, other: &Self) {
        self.reached = self.reached.max(other.reached);
        for (now, &old) in self.best.iter_mut().zip(&other.best) {
            if old != 0 && (*now == 0 || old < *now) {
                *now = old;
            }
        }
    }
    pub fn score(&self) -> (u8, u64) {
        let completed = self
            .best
            .iter()
            .take(usize::from(self.reached))
            .take_while(|&&v| v > 0);
        completed.fold((0, 0), |(n, total), &steps| {
            (n + 1, total + u64::from(steps))
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub key: [u8; 25],
    pub progress: Progress,
}
fn decimal(bytes: &[u8]) -> Option<u32> {
    let s = std::str::from_utf8(bytes).ok()?.trim_start_matches(' ');
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
        None
    } else {
        s.parse().ok()
    }
}
impl Record {
    pub fn unpack(name: &[u8], data: &[u8]) -> Option<Self> {
        if data.len() != 286 || data[..9] != record_check(name, &data[9..]) {
            return None;
        }
        let reached = u8::try_from(decimal(&data[34..36])?).ok()?;
        if !(1..=50).contains(&reached) {
            return None;
        }
        let mut best = [0; 50];
        for (v, field) in best.iter_mut().zip(data[36..].as_chunks::<5>().0) {
            *v = decimal(field)?;
        }
        Some(Self {
            key: data[9..34].try_into().ok()?,
            progress: Progress { reached, best },
        })
    }
    pub fn pack(&self, name: &[u8]) -> Vec<u8> {
        let mut body = self.key.to_vec();
        body.extend(format!("{:2}", self.progress.reached).bytes());
        // The original copies the first five characters of its right-aligned decimal field.
        for n in self.progress.best {
            body.extend(format!("{n:5}").bytes().take(5));
        }
        let mut data = record_check(name, &body).to_vec();
        data.extend(body);
        data
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rank {
    pub name: String,
    pub floors: u8,
    pub steps: u64,
}
impl Rank {
    pub const WIN16_MAX_STEPS: u64 = 99_999_999;
    fn check(&self, rank: u8, name: &[u8], legacy_steps: u32) -> [u8; 9] {
        let mut letters = Letters::new(
            BASE + u32::from(rank) + u32::from(self.floors) + legacy_steps,
            321 + u32::from(rank),
        );
        letters.random(10); // Code5:084b changes the now-unused rank on the Pascal stack.
        let floor = u32::from(self.floors) + letters.random(10) + 3;
        let steps = legacy_steps + letters.random(10) + 13;
        for (mut value, digits) in [(floor, 3), (steps, 8)] {
            for _ in 0..digits {
                for modulus in [9, 11, 13] {
                    letters.add(value % modulus, 1);
                }
                value /= 10;
            }
        }
        let mut letters = letters.bytes(name, 3);
        letters.add(0, 3);
        letters.add(name.len() as u32, 3);
        letters.finish()
    }
    pub fn unpack(rank: u8, data: &[u8]) -> Option<Self> {
        if !(21..=44).contains(&data.len()) {
            return None;
        }
        let floors = u8::try_from(decimal(&data[9..12])?).ok()?;
        if !(1..=50).contains(&floors) {
            return None;
        }
        let steps = decimal(&data[12..20])?;
        let record = Self {
            name: decode(&data[20..]),
            floors,
            steps: u64::from(steps),
        };
        (data[..9] == record.check(rank, &data[20..], steps)).then_some(record)
    }
    pub fn pack(&self, rank: u8) -> Vec<u8> {
        let name = encode(&self.name).expect("validated Win16 player name");
        let legacy_steps = self.steps.min(Self::WIN16_MAX_STEPS) as u32;
        let mut out = self.check(rank, &name, legacy_steps).to_vec();
        out.extend(format!("{:3}{:8}", self.floors, legacy_steps).bytes());
        out.extend(name);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fiches_et_classement_identiques_aux_deux_executables() {
        for row in include_str!("../analyse/profils-win16.tsv").lines().skip(1) {
            let f: Vec<_> = row.split('\t').collect();
            let name = encode(f[0]).unwrap();
            let key = player_key(&name, &encode(f[1]).unwrap());
            let mut progress = Progress {
                reached: f[2].parse().unwrap(),
                ..Default::default()
            };
            for (slot, v) in progress.best.iter_mut().zip(f[4].split(',')) {
                *slot = v.parse().unwrap();
            }
            let record = Record { key, progress };
            assert_eq!(record.pack(&name), f[5].as_bytes());
            assert_eq!(Record::unpack(&name, f[5].as_bytes()), Some(record.clone()));
            let (floors, steps) = record.progress.score();
            let entry = Rank {
                name: f[0].to_owned(),
                floors,
                steps,
            };
            let rank = f[3].parse().unwrap();
            let bytes = entry.pack(rank);
            assert_eq!(&bytes[..9], f[6].as_bytes());
            assert_eq!(Rank::unpack(rank, &bytes), Some(entry));
        }
    }
}
