use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Langue {
    Francais,
    #[default]
    English,
    Espanol,
    Deutsch,
    Italiano,
    Nederlands,
    PortuguesBrasil,
    PortuguesPortugal,
    Russe,
    Japonais,
    Coreen,
    ChinoisSimplifie,
    ChinoisTraditionnel,
}

pub const LANGUES: [Langue; 13] = [
    Langue::Francais,
    Langue::English,
    Langue::Espanol,
    Langue::Deutsch,
    Langue::Italiano,
    Langue::Nederlands,
    Langue::PortuguesBrasil,
    Langue::PortuguesPortugal,
    Langue::Russe,
    Langue::Japonais,
    Langue::Coreen,
    Langue::ChinoisSimplifie,
    Langue::ChinoisTraditionnel,
];

// Le fichier de chaque langue est validé par build.rs, puis inclus dans le binaire.
// Une nouvelle ligne de texte nécessite une entrée dans chaque traduction.
const NB_TEXTES: usize = Texte::Ok as usize + 1;
const NB_AIDE: usize = 16;
const NB_EDITEUR: usize = 11;
const DEBUT_AIDE: usize = Texte::NouvellePartie as usize;
const NB_LIGNES: usize = NB_TEXTES + NB_AIDE + NB_EDITEUR;
type Catalogue = [&'static str; NB_LIGNES];

impl Langue {
    pub fn code(self) -> &'static str {
        match self {
            Self::Francais => "fr",
            Self::English => "en",
            Self::Espanol => "es",
            Self::Deutsch => "de",
            Self::Italiano => "it",
            Self::Nederlands => "nl",
            Self::PortuguesBrasil => "pt-BR",
            Self::PortuguesPortugal => "pt-PT",
            Self::Russe => "ru",
            Self::Japonais => "ja",
            Self::Coreen => "ko",
            Self::ChinoisSimplifie => "zh-Hans",
            Self::ChinoisTraditionnel => "zh-Hant",
        }
    }

    pub fn nom(self) -> &'static str {
        match self {
            Self::Francais => "Français",
            Self::English => "English",
            Self::Espanol => "Español",
            Self::Deutsch => "Deutsch",
            Self::Italiano => "Italiano",
            Self::Nederlands => "Nederlands",
            Self::PortuguesBrasil => "Português (Brasil)",
            Self::PortuguesPortugal => "Português (Portugal)",
            Self::Russe => "Русский",
            Self::Japonais => "日本語",
            Self::Coreen => "한국어",
            Self::ChinoisSimplifie => "简体中文",
            Self::ChinoisTraditionnel => "繁體中文",
        }
    }

    pub fn fichier_manuel(self) -> &'static str {
        match self {
            Self::Francais => "manuel-francais.html",
            Self::English => "manual-english.html",
            Self::Espanol => "manual-es.html",
            Self::Deutsch => "manuel-allemand.html",
            Self::Italiano => "manual-it.html",
            Self::Nederlands => "manual-nl.html",
            Self::PortuguesBrasil => "manual-pt-BR.html",
            Self::PortuguesPortugal => "manual-pt-PT.html",
            Self::Russe => "manual-ru.html",
            Self::Japonais => "manual-ja.html",
            Self::Coreen => "manual-ko.html",
            Self::ChinoisSimplifie => "manual-zh-Hans.html",
            Self::ChinoisTraditionnel => "manual-zh-Hant.html",
        }
    }

    pub fn reconnaitre(tag: &str) -> Option<Self> {
        let locale = tag.trim().split(['.', '@']).next()?;
        let mut parts = locale.split(['-', '_']);
        let base = parts.next()?.to_ascii_lowercase();
        let subtags: Vec<_> = parts.map(str::to_ascii_lowercase).collect();
        let has = |s: &str| subtags.iter().any(|v| v == s);
        match base.as_str() {
            "pt" if has("br") || subtags.is_empty() => Some(Self::PortuguesBrasil),
            "pt" => Some(Self::PortuguesPortugal),
            "zh" if has("hant") || (!has("hans") && (has("tw") || has("hk") || has("mo"))) => {
                Some(Self::ChinoisTraditionnel)
            }
            "zh" => Some(Self::ChinoisSimplifie),
            _ => LANGUES.into_iter().find(|l| l.code() == base),
        }
    }

    fn premiere_disponible(tags: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        tags.into_iter()
            .find_map(|s| Self::reconnaitre(s.as_ref()))
            .unwrap_or_default()
    }

    pub fn du_systeme() -> Self {
        Self::premiere_disponible(banana_sdl_platform::preferred_languages())
    }

    fn catalogue(self) -> &'static Catalogue {
        match self {
            Self::Francais => &include!(concat!(env!("OUT_DIR"), "/fr.rs")),
            Self::English => &include!(concat!(env!("OUT_DIR"), "/en.rs")),
            Self::Espanol => &include!(concat!(env!("OUT_DIR"), "/es.rs")),
            Self::Deutsch => &include!(concat!(env!("OUT_DIR"), "/de.rs")),
            Self::Italiano => &include!(concat!(env!("OUT_DIR"), "/it.rs")),
            Self::Nederlands => &include!(concat!(env!("OUT_DIR"), "/nl.rs")),
            Self::PortuguesBrasil => &include!(concat!(env!("OUT_DIR"), "/pt-BR.rs")),
            Self::PortuguesPortugal => &include!(concat!(env!("OUT_DIR"), "/pt-PT.rs")),
            Self::Russe => &include!(concat!(env!("OUT_DIR"), "/ru.rs")),
            Self::Japonais => &include!(concat!(env!("OUT_DIR"), "/ja.rs")),
            Self::Coreen => &include!(concat!(env!("OUT_DIR"), "/ko.rs")),
            Self::ChinoisSimplifie => &include!(concat!(env!("OUT_DIR"), "/zh-Hans.rs")),
            Self::ChinoisTraditionnel => &include!(concat!(env!("OUT_DIR"), "/zh-Hant.rs")),
        }
    }

    pub fn texte(self, msg: Texte) -> &'static str {
        let i = msg as usize;
        let offset = if i < DEBUT_AIDE {
            0
        } else {
            NB_AIDE + NB_EDITEUR
        };
        self.catalogue()[i + offset]
    }

    pub fn aide(self) -> &'static [&'static str] {
        &self.catalogue()[DEBUT_AIDE..DEBUT_AIDE + NB_AIDE]
    }
    pub fn aide_editeur(self) -> &'static [&'static str] {
        &self.catalogue()[DEBUT_AIDE + NB_AIDE..DEBUT_AIDE + NB_AIDE + NB_EDITEUR]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChoixLangue {
    #[default]
    Systeme,
    Fixe(Langue),
}

impl ChoixLangue {
    pub fn effective(self, systeme: Langue) -> Langue {
        match self {
            Self::Systeme => systeme,
            Self::Fixe(langue) => langue,
        }
    }

    pub fn lire(p: &Path) -> Self {
        let s = std::fs::read_to_string(p).unwrap_or_default();
        LANGUES
            .into_iter()
            .find(|l| l.code() == s.trim())
            .map(Self::Fixe)
            .unwrap_or(Self::Systeme)
    }

    pub fn ecrire(self, p: &Path) -> std::io::Result<()> {
        let valeur = match self {
            Self::Systeme => "auto",
            Self::Fixe(langue) => langue.code(),
        };
        let temp = p.with_extension(format!("{}.tmp", std::process::id()));
        let result = std::fs::write(&temp, valeur).and_then(|_| std::fs::rename(&temp, p));
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Texte {
    Titre,
    CreditMiseAJour,
    Options,
    Graphismes,
    Langue,
    Choisir,
    Accueil,
    Fin,
    EnJeu,
    EnJeuFacile,
    FacileOn,
    FacileOff,
    Inaccessible,
    Garde,
    SonOff,
    SonOn,
    Pas,
    Continu,
    Sauve,
    Echec,
    Vide,
    Aide,
    ManuelIndisponible,
    ProfilSauve,
    Entrainement,
    Pause,
    Reprendre,
    Rejouer,
    CalculSolution,
    Solution,
    SolutionMinimale,
    SolutionIntrouvable,
    SolutionIndisponible,
    RejeuEnCours,
    AucunRejeu,
    RejeuIllisible,
    FinRejeu,
    EditeurAide,
    EditeurTitre,
    EssaiPerso,
    EtageTermine,
    Verification,
    Soluble,
    Insoluble,
    Indecis,
    SansBerti,
    PlusieursBerti,
    SansPeau,
    EtageEnregistre,
    EtageIllisible,
    // Libellés de menus et de dialogues, après les deux blocs d’aide.
    NouvellePartie,
    OuvrirPartie,
    EnregistrerPartie,
    DernierEssai,
    Quitter,
    PasMenu,
    SonMenu,
    FacileMenu,
    RejouerEtage,
    EditerEtage,
    MotDePasseMenu,
    Classement,
    LangueMenu,
    APropos,
    Regles,
    Clavier,
    Commandes,
    Emploi,
    UtiliserAide,
    JeuMenu,
    OptionsMenu,
    InfoMenu,
    Annuler,
    Oui,
    Non,
    Erreur,
    Enregistrement,
    EcritureOptions,
    Confirmer,
    AncienPasse,
    NouveauPasse,
    NomJoueur,
    MotDePasse,
    ParcourirJoueurs,
    PartieNeuve,
    UnitesPas,
    Etage,
    ParcourirEtages,
    Place,
    Etages,
    ColonnePas,
    Nom,
    Auteurs,
    Editeurs,
    NomIncorrect,
    PasseIncorrect,
    Existe,
    Introuvable,
    Illisible,
    Indisponible,
    PauseMenu,
    Index,
    Version,
    Ok,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respecte_l_ordre_des_langues_et_leurs_variantes() {
        use Langue::*;
        for (locale, attendu) in [
            ("es-MX", Espanol),
            ("en_US.UTF-8", English),
            ("fr-CA", Francais),
            ("zh-Hant-CN", ChinoisTraditionnel),
            ("zh_TW", ChinoisTraditionnel),
            ("zh-Hans-HK", ChinoisSimplifie),
            ("zh-SG", ChinoisSimplifie),
            ("zh-HK", ChinoisTraditionnel),
            ("zh", ChinoisSimplifie),
            ("pt-br", PortuguesBrasil),
            ("pt_PT.UTF-8", PortuguesPortugal),
            ("pt-AO", PortuguesPortugal),
            ("ru_RU", Russe),
            ("ko-KR", Coreen),
        ] {
            assert_eq!(Langue::premiere_disponible(["xx", locale, "de"]), attendu);
        }
        assert_eq!(Langue::premiere_disponible(["sv", "dk", "C"]), English);
        assert_eq!(Langue::premiere_disponible([] as [&str; 0]), English);
    }

    #[test]
    fn treize_catalogues_complets_et_distincts() {
        for (i, l) in LANGUES.into_iter().enumerate() {
            assert_eq!(Langue::reconnaitre(l.code()), Some(l));
            assert!(l.catalogue().iter().all(|s| !s.trim().is_empty()));
            for line in l.catalogue().iter().copied().chain([l.nom()]) {
                for ch in line.chars() {
                    assert!(crate::police::has_glyph(ch), "{l:?} : {ch}");
                }
            }
            for other in &LANGUES[..i] {
                assert_ne!(other.nom(), l.nom());
                assert_ne!(other.fichier_manuel(), l.fichier_manuel());
                assert_ne!(other.catalogue(), l.catalogue());
            }
        }
    }
}
