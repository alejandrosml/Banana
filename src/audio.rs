use sdl3::audio::{AudioFormat, AudioSpec, AudioSpecWAV, AudioStreamOwner};
use sdl3::AudioSubsystem;
use sdl3::iostream::IOStream;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::Read;
use std::time::{Duration, Instant};

/// Fréquence de sortie, un octet par échantillon, en mono.
const RATE: i32 = 22050;
/// Silence au bout duquel la sortie se referme hors partie. Tant qu’elle est ouverte, SDL lui
/// envoie du silence sans arrêt : un fil se réveille des dizaines de fois par seconde, et
/// Windows comme macOS voient un flux audio actif, qui empêche la mise en veille.
const IDLE: Duration = Duration::from_secs(30);

pub struct Sounds {
    audio: AudioSubsystem,
    output: AudioSpec,
    clips: BTreeMap<&'static str, Vec<u8>>,
    /// Flux de sortie, fermé après `IDLE` de silence hors partie et rouvert au besoin.
    stream: RefCell<Option<AudioStreamOwner>>,
    /// Fin prévue du dernier son joué.
    until: Cell<Instant>,
    /// Un échec de réouverture est déjà noté au journal : les suivants ne le sont pas.
    failed: Cell<bool>,
}
impl Sounds {
    pub fn open(sdl: &sdl3::Sdl) -> Result<Self, Box<dyn std::error::Error>> {
        let audio = sdl.audio()?;
        let output = AudioSpec::new(Some(RATE), Some(1), Some(AudioFormat::U8));
        let mut clips = BTreeMap::new();
        macro_rules! clips {($($n:literal),*)=>{[$(($n,include_bytes!(concat!("../ressources/sons/",$n,".wav")).as_slice())),*]}}
        for (name, bytes) in clips![
            "NEWPLANE", "ABOUT", "CHART", "CLICK", "GETPOINT", "OPENDOOR", "ARGL", "WOW", "YEAH",
            "ATTACK1", "ATTACK2", "GAMEEND"
        ] {
            let wav = AudioSpecWAV::load_wav_rw(&mut IOStream::from_bytes(bytes)?)?;
            let source = AudioSpec::new(
                Some(wav.freq),
                Some(i32::from(wav.channels)),
                Some(wav.format),
            );
            let mut converter = audio.new_stream(Some(&source), Some(&output))?;
            converter.put_data(wav.buffer())?;
            converter.flush()?;
            let mut data = Vec::new();
            converter.read_to_end(&mut data)?;
            if data.is_empty() {
                return Err(format!("WAV vide : {name}").into());
            }
            clips.insert(name, data);
        }
        let sounds = Self { audio, output, clips, stream: RefCell::new(None), until: Cell::new(Instant::now()), failed: Cell::new(false) };
        // Ouverte dès le départ, la sortie est vérifiée et prête pour le premier son.
        sounds.wake()?;
        Ok(sounds)
    }
    /// Ouvre la sortie si elle est fermée.
    pub fn wake(&self) -> Result<(), sdl3::Error> {
        let mut stream = self.stream.borrow_mut();
        if stream.is_none() {
            // Sur l’identifiant par défaut, SDL n’ouvre qu’un périphérique logique, que la
            // destruction du flux referme avec le matériel. Un périphérique ouvert d’abord
            // à part resterait ouvert, et la sortie ne se fermerait jamais.
            let opened = self.audio.default_playback_device().open_device_stream(Some(&self.output));
            let opened = match opened.and_then(|opened| opened.resume().map(|_| opened)) {
                Ok(opened) => opened,
                Err(error) => {
                    if !self.failed.replace(true) {
                        crate::journal::note(format!("Sortie son indisponible : {error}"));
                    }
                    return Err(error);
                }
            };
            self.failed.set(false);
            *stream = Some(opened);
            self.until.set(Instant::now());
        }
        Ok(())
    }
    pub fn play(&self, name: &str) {
        let Some(data) = self.clips.get(name) else { return };
        // Sortie indisponible : ce son est perdu, le suivant la rouvrira s’il le peut.
        if self.wake().is_err() {
            return;
        }
        if let Some(stream) = self.stream.borrow().as_ref() {
            let _ = stream.clear().and_then(|_| stream.put_data(data)).and_then(|_| stream.flush());
            let length = Duration::from_secs_f64(data.len() as f64 / f64::from(RATE));
            self.until.set(Instant::now() + length);
        }
    }
    pub fn stop(&self) {
        if let Some(stream) = self.stream.borrow().as_ref() {
            let _ = stream.clear();
            self.until.set(Instant::now());
        }
    }
    /// Le silence ne compte qu’à partir de maintenant.
    pub fn extend(&self) {
        self.until.set(self.until.get().max(Instant::now()));
    }
    /// Instant à partir duquel la sortie ouverte, restée muette, peut se fermer.
    pub fn idle_deadline(&self) -> Option<Instant> {
        self.stream.borrow().as_ref().map(|_| self.until.get() + IDLE)
    }
    /// Ferme la sortie : SDL cesse d’y envoyer du silence et le système peut se mettre en veille.
    pub fn release(&self) {
        self.stream.borrow_mut().take();
    }
}
