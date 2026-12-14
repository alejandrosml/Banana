//! Le planificateur du mode facile, sur son propre fil.
//!
//! Le guide répond à part : la fenêtre ne se fige plus pendant ses recherches. Juste après
//! chaque tour, il prépare déjà la réponse du tour suivant, sur la partie telle qu’elle sera
//! à ce moment-là, et le tour la trouve en général prête. Comme le guide compte son travail
//! au lieu du temps, une réponse ne dépend que des questions posées et de leur ordre, jamais
//! de la vitesse de la machine ni de l’instant où elle arrive. Un tour qui attend encore la
//! sienne patiente sans figer la fenêtre : le temps du jeu s’arrête avec lui.
use banana_fr::guide::{Advice, Guide};
use banana_fr::{Direction, Game};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};

/// Événement SDL envoyé par le fil du guide à chaque réponse : il réveille la boucle du jeu.
pub struct Wake;

/// Question que pose un tour au guide.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Question {
    /// Prochain pas vers la case cliquée.
    Advise { target: usize },
    /// Écart éventuel de Berti à l’arrêt, devant un monstre.
    Guard,
}

/// Réponse du guide, dans l’ordre des questions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Done,
    Reachable(bool),
    /// Conseil, et vrai si Berti patiente ou s’écarte à cause d’un monstre.
    Advice(Advice, bool),
    Guard(Option<Direction>),
}

enum Job {
    Reset,
    Reachable { game: Box<Game>, target: usize },
    Ask { question: Question, game: Box<Game>, button: bool },
}

fn answer(guide: &mut Guide, job: Job) -> Answer {
    match job {
        Job::Reset => {
            guide.reset();
            Answer::Done
        }
        Job::Reachable { game, target } => Answer::Reachable(guide.reachable(&game, target)),
        Job::Ask { question: Question::Advise { target }, game, button } => {
            let advice = guide.advise(&game, button, target);
            Answer::Advice(advice, guide.holding())
        }
        Job::Ask { question: Question::Guard, game, button } => Answer::Guard(guide.guard(&game, button)),
    }
}

/// Ce qu’attend chaque question encore sans réponse, dans l’ordre où elles ont été posées.
enum Waiting {
    Reset,
    /// Clic sur `cell`, posé avant l’arrêt de Berti numéro `generation`.
    Click { generation: u64, cell: usize },
    /// Réponse au tour `turn`, sur cette partie et ce bouton : préparée juste après le tour
    /// d’avant, ou demandée par le tour lui-même.
    Prepared { generation: u64, turn: u64, question: Question, game: Box<Game>, button: bool },
}

enum Worker {
    /// Réponses calculées aussitôt, sur le fil appelant : tests et contrôles.
    Inline { guide: Box<Guide>, answers: VecDeque<Answer> },
    Thread { jobs: Sender<Job>, answers: Receiver<Answer> },
    /// Le fil du guide s’est arrêté : Berti ne reçoit plus de conseil.
    Gone,
}

pub struct Planner {
    worker: Worker,
    waiting: VecDeque<Waiting>,
    /// Arrêts de Berti : chacun rend caduques les réponses aux questions posées avant.
    generation: u64,
    /// Dernière réponse arrivée pour un tour, avec ce qu’elle suppose : tour, question,
    /// partie, bouton.
    prepared: Option<(u64, Question, Box<Game>, bool, Answer)>,
    /// Réponses aux clics encore à appliquer : case et accessibilité.
    clicks: VecDeque<(usize, bool)>,
}

impl Planner {
    fn with(worker: Worker) -> Self {
        Self { worker, waiting: VecDeque::new(), generation: 0, prepared: None, clicks: VecDeque::new() }
    }
    /// Guide sur le fil appelant.
    pub fn inline() -> Self {
        Self::with(Worker::Inline { guide: Box::new(Guide::new()), answers: VecDeque::new() })
    }
    /// Guide sur son propre fil ; `wake` réveille la boucle du jeu après chaque réponse.
    pub fn threaded(wake: Box<dyn Fn() + Send>) -> Self {
        let (jobs, requests) = channel::<Job>();
        let (replies, answers) = channel();
        let spawned = std::thread::Builder::new().name("Banana-guide".into()).spawn(move || {
            let mut guide = Guide::new();
            while let Ok(job) = requests.recv() {
                if replies.send(answer(&mut guide, job)).is_err() {
                    break;
                }
                wake();
            }
        });
        // Sans fil, le guide répond sur celui du jeu, comme avant.
        match spawned {
            Ok(_) => Self::with(Worker::Thread { jobs, answers }),
            Err(_) => Self::inline(),
        }
    }
    /// Guide des tests et des contrôles, qui répond sur le fil appelant.
    #[cfg(test)]
    pub fn guide(&self) -> &Guide {
        match &self.worker {
            Worker::Inline { guide, .. } => guide,
            _ => panic!("guide sur un autre fil"),
        }
    }

    fn send(&mut self, job: Job, waiting: Waiting) {
        match &mut self.worker {
            Worker::Inline { guide, answers } => answers.push_back(answer(guide, job)),
            Worker::Thread { jobs, .. } => {
                if jobs.send(job).is_err() {
                    crate::journal::note("Le guide du mode facile s’est arrêté.");
                    self.worker = Worker::Gone;
                }
            }
            Worker::Gone => {}
        }
        self.waiting.push_back(waiting);
    }
    /// Berti s’arrête : le guide oublie son chemin, et les réponses aux questions posées
    /// avant ne servent plus.
    pub fn reset(&mut self) {
        self.generation += 1;
        self.prepared = None;
        self.clicks.clear();
        self.send(Job::Reset, Waiting::Reset);
    }
    /// Le joueur clique `cell` : le guide vérifie que Berti peut la rejoindre.
    pub fn ask_click(&mut self, game: &Game, cell: usize) {
        let generation = self.generation;
        self.send(Job::Reachable { game: Box::new(game.clone()), target: cell }, Waiting::Click { generation, cell });
    }
    /// Prépare la réponse du tour `turn`, sur la partie et le bouton qu’il trouvera.
    pub fn prepare(&mut self, turn: u64, question: Question, game: Game, button: bool) {
        let generation = self.generation;
        let job = Job::Ask { question, game: Box::new(game.clone()), button };
        self.send(job, Waiting::Prepared { generation, turn, question, game: Box::new(game), button });
    }
    /// Range les réponses arrivées.
    pub fn poll(&mut self) {
        loop {
            let answer = match &mut self.worker {
                Worker::Inline { answers, .. } => answers.pop_front(),
                Worker::Thread { answers, .. } => match answers.try_recv() {
                    Ok(answer) => Some(answer),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => {
                        crate::journal::note("Le guide du mode facile s’est arrêté.");
                        self.worker = Worker::Gone;
                        continue;
                    }
                },
                // Plus de guide : chaque question reçoit la réponse la plus prudente.
                Worker::Gone => self.waiting.front().map(|waiting| match waiting {
                    Waiting::Reset => Answer::Done,
                    Waiting::Click { .. } => Answer::Reachable(false),
                    Waiting::Prepared { question: Question::Advise { .. }, .. } => Answer::Advice(Advice::Unreachable, false),
                    Waiting::Prepared { question: Question::Guard, .. } => Answer::Guard(None),
                }),
            };
            let Some(answer) = answer else { return };
            let Some(waiting) = self.waiting.pop_front() else { return };
            match waiting {
                Waiting::Reset => {}
                Waiting::Click { generation, cell } => {
                    if generation == self.generation {
                        self.clicks.push_back((cell, answer == Answer::Reachable(true)));
                    }
                }
                Waiting::Prepared { generation, turn, question, game, button } => {
                    if generation == self.generation {
                        self.prepared = Some((turn, question, game, button, answer));
                    }
                }
            }
        }
    }
    /// Prochaine réponse à un clic, à appliquer.
    pub fn take_click(&mut self) -> Option<(usize, bool)> {
        self.clicks.pop_front()
    }
    /// Un clic attend encore sa réponse : le tour doit l’attendre, elle peut fixer la case
    /// à rejoindre.
    pub fn clicks_pending(&self) -> bool {
        self.waiting.iter().any(|w| matches!(w, Waiting::Click { generation, .. } if *generation == self.generation))
    }
    /// Réponse à la question du tour `turn`, si elle est arrivée. Sinon la question part,
    /// à moins qu’une réponse préparée sur la même partie soit en route, et le tour attend.
    pub fn answer_for_turn(&mut self, turn: u64, question: Question, game: &Game, button: bool) -> Option<Answer> {
        let matches = |t: u64, q: Question, g: &Game, b: bool| t == turn && q == question && b == button && g == game;
        self.poll();
        if let Some((t, q, g, b, answer)) = self.prepared.take()
            && matches(t, q, &g, b) {
            return Some(answer);
        }
        let awaited = self.waiting.iter().any(|w| match w {
            Waiting::Prepared { generation, turn: t, question: q, game: g, button: b } => {
                *generation == self.generation && matches(*t, *q, g, *b)
            }
            _ => false,
        });
        if !awaited {
            self.prepare(turn, question, game.clone(), button);
            self.poll();
            if let Some((t, q, g, b, answer)) = self.prepared.take()
                && matches(t, q, &g, b) {
                return Some(answer);
            }
        }
        None
    }
}
