//! Paquets de plugins : un dossier par plugin dans le dossier `plugins`,
//! avec un manifeste `plugin.json` et, pour le type `powershell`, un script.
//!
//! ```text
//! plugins\
//!   onduleur-apc\
//!     plugin.json
//!     plugin.ps1
//! ```
//!
//! Le format complet est décrit dans `plugins\README.md`.

use crate::config::Plugin;
use crate::secret;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct Manifeste {
    pub id: String,
    pub nom: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub auteur: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icone: String,
    /// `powershell` ou `url`
    #[serde(rename = "type")]
    pub genre: String,
    /// Script à lancer (type `powershell`), relatif au dossier du plugin.
    #[serde(default)]
    pub script: String,
    /// URL à appeler (type `url`), avec des `{{cle}}` remplacés par les paramètres.
    #[serde(default)]
    pub url: String,
    /// En-têtes HTTP (type `url`), avec des `{{cle}}` eux aussi.
    #[serde(default)]
    pub entetes: BTreeMap<String, String>,
    #[serde(default = "trente")]
    pub intervalle_s: u64,
    #[serde(default)]
    pub parametres: Vec<Parametre>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Parametre {
    pub cle: String,
    #[serde(default)]
    pub libelle: String,
    /// `texte`, `nombre`, `case` ou `secret`
    #[serde(rename = "type", default = "texte")]
    pub genre: String,
    #[serde(default)]
    pub defaut: Option<serde_json::Value>,
    #[serde(default)]
    pub requis: bool,
    #[serde(default)]
    pub aide: String,
}

fn trente() -> u64 {
    30
}
fn texte() -> String {
    "texte".into()
}

impl Parametre {
    pub fn libelle(&self) -> &str {
        if self.libelle.is_empty() {
            &self.cle
        } else {
            &self.libelle
        }
    }
    pub fn est_secret(&self) -> bool {
        self.genre == "secret"
    }
    pub fn valeur_defaut(&self) -> String {
        match &self.defaut {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Null) | None => String::new(),
            Some(v) => v.to_string(),
        }
    }
}

/// Un paquet trouvé sur le disque.
#[derive(Debug, Clone)]
pub struct Paquet {
    pub dossier: PathBuf,
    pub manifeste: Result<Manifeste, String>,
}

impl Paquet {
    pub fn id(&self) -> String {
        match &self.manifeste {
            Ok(m) => m.id.clone(),
            Err(_) => self
                .dossier
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
        }
    }
}

/// Dossier des plugins : réglage, sinon `plugins` dans le dossier courant
/// (lancement par `cargo run`), sinon à côté de l'exécutable.
pub fn dossier(reglage: &str) -> PathBuf {
    if !reglage.trim().is_empty() {
        return PathBuf::from(reglage.trim());
    }
    let courant = std::env::current_dir().map(|d| d.join("plugins"));
    if let Ok(d) = &courant
        && d.is_dir()
    {
        return d.clone();
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("plugins")))
        .filter(|d| d.is_dir())
        .or(courant.ok())
        .unwrap_or_else(|| PathBuf::from("plugins"))
}

/// Liste les paquets du dossier (un sous-dossier avec un `plugin.json`).
pub fn scanner(dossier: &Path) -> Vec<Paquet> {
    let Ok(entrees) = std::fs::read_dir(dossier) else {
        return Vec::new();
    };
    let mut paquets: Vec<Paquet> = entrees
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.join("plugin.json").is_file())
        .map(|d| {
            let manifeste = std::fs::read_to_string(d.join("plugin.json"))
                .map_err(|e| e.to_string())
                .and_then(|t| {
                    serde_json::from_str::<Manifeste>(t.trim_start_matches('\u{feff}'))
                        .map_err(|e| format!("plugin.json invalide : {e}"))
                })
                .and_then(valider);
            Paquet {
                dossier: d,
                manifeste,
            }
        })
        .collect();
    paquets.sort_by_key(|p| p.id());
    paquets
}

fn valider(m: Manifeste) -> Result<Manifeste, String> {
    if m.id.trim().is_empty() || m.nom.trim().is_empty() {
        return Err("« id » et « nom » sont obligatoires".into());
    }
    match m.genre.as_str() {
        "powershell" if m.script.trim().is_empty() => {
            Err("type powershell : « script » est obligatoire".into())
        }
        "url" if m.url.trim().is_empty() => Err("type url : « url » est obligatoire".into()),
        "powershell" | "url" => Ok(m),
        autre => Err(format!("type « {autre} » inconnu (powershell ou url)")),
    }
}

/// Ce qu'il faut exécuter pour un plugin.
#[derive(Debug, Clone)]
pub enum Source {
    /// Ligne de commande libre (plugin manuel).
    Commande(String),
    /// URL avec en-têtes.
    Url {
        url: String,
        entetes: Vec<(String, String)>,
    },
    /// Script PowerShell d'un paquet, avec ses paramètres en variables d'environnement.
    PowerShell {
        script: PathBuf,
        dossier: PathBuf,
        env: Vec<(String, String)>,
    },
    /// Paquet introuvable ou invalide.
    Erreur(String),
}

/// Valeurs des paramètres d'un plugin (secrets compris).
pub fn valeurs(p: &Plugin, m: &Manifeste) -> Vec<(Parametre, String)> {
    m.parametres
        .iter()
        .map(|par| {
            let v = if par.est_secret() {
                secret::lire_plugin(p.id, &par.cle).unwrap_or_default()
            } else {
                p.parametres
                    .get(&par.cle)
                    .cloned()
                    .unwrap_or_else(|| par.valeur_defaut())
            };
            (par.clone(), v)
        })
        .collect()
}

fn remplacer(modele: &str, valeurs: &[(Parametre, String)]) -> String {
    let mut s = modele.to_string();
    for (p, v) in valeurs {
        s = s.replace(&format!("{{{{{}}}}}", p.cle), v);
    }
    s
}

/// Prépare l'exécution d'un plugin (manuel ou paquet).
pub fn source(p: &Plugin, paquets: &[Paquet]) -> Source {
    if p.paquet.is_empty() {
        return if p.source == "url" {
            Source::Url {
                url: p.url.clone(),
                entetes: Vec::new(),
            }
        } else {
            Source::Commande(p.commande.clone())
        };
    }
    let Some(paquet) = paquets.iter().find(|q| q.id() == p.paquet) else {
        return Source::Erreur(format!(
            "paquet « {} » introuvable dans le dossier des plugins",
            p.paquet
        ));
    };
    let m = match &paquet.manifeste {
        Ok(m) => m,
        Err(e) => return Source::Erreur(e.clone()),
    };
    let valeurs = valeurs(p, m);
    if let Some((par, _)) = valeurs
        .iter()
        .find(|(par, v)| par.requis && v.trim().is_empty())
    {
        return Source::Erreur(format!(
            "paramètre « {} » à renseigner (clic droit → Modifier)",
            par.libelle()
        ));
    }
    match m.genre.as_str() {
        "url" => Source::Url {
            url: remplacer(&m.url, &valeurs),
            entetes: m
                .entetes
                .iter()
                .map(|(k, v)| (k.clone(), remplacer(v, &valeurs)))
                .collect(),
        },
        _ => Source::PowerShell {
            script: paquet.dossier.join(&m.script),
            dossier: paquet.dossier.clone(),
            env: valeurs
                .into_iter()
                .map(|(par, v)| {
                    (
                        format!("PD_{}", par.cle.to_uppercase().replace(['-', ' '], "_")),
                        v,
                    )
                })
                .collect(),
        },
    }
}
