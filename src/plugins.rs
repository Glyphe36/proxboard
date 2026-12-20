//! Tuiles plugin : une URL ou une commande renvoie du JSON, que l'appli
//! dessine dans le style du tableau de bord.
//!
//! Format (toutes les clés sont facultatives) :
//! ```json
//! {
//!   "titre": "APC Back-UPS Pro",
//!   "sous_titre": "Onduleur du bureau",
//!   "badge": { "texte": "SUR BATTERIE", "couleur": "orange" },
//!   "elements": [
//!     { "type": "cercle", "valeur": 64, "max": 100, "texte": "64 %",
//!       "lignes": [ { "libelle": "Autonomie", "valeur": "14:00" } ] },
//!     { "type": "barre", "libelle": "Charge", "valeur": 58, "max": 100, "texte": "58 %" },
//!     { "type": "ligne", "libelle": "Entrée", "valeur": "230 V" },
//!     { "type": "cases", "cases": [ { "valeur": "0 V", "libelle": "ENTRÉE" } ] },
//!     { "type": "texte", "texte": "198.51.100.42", "taille": 22 }
//!   ]
//! }
//! ```
//! Couleurs : `accent`, `vert`, `orange`, `rouge`, `bleu`, `gris` ou `#RRGGBB`.

use crate::paquets::Source;
use crate::theme::*;
use eframe::egui::{Align2, Color32, CornerRadius, Painter, Rect, pos2, vec2};
use serde::Deserialize;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Contenu {
    /// Si présent, la tuile affiche ce message d'erreur (convention des plugins).
    pub erreur: Option<String>,
    pub titre: Option<String>,
    pub sous_titre: Option<String>,
    pub badge: Option<Badge>,
    pub elements: Vec<Element>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Badge {
    pub texte: String,
    pub couleur: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Element {
    Cercle {
        valeur: f64,
        #[serde(default = "cent")]
        max: f64,
        #[serde(default)]
        texte: Option<String>,
        #[serde(default)]
        couleur: Option<String>,
        #[serde(default)]
        lignes: Vec<Ligne>,
    },
    Barre {
        #[serde(default)]
        libelle: String,
        valeur: f64,
        #[serde(default = "cent")]
        max: f64,
        #[serde(default)]
        texte: Option<String>,
        #[serde(default)]
        couleur: Option<String>,
    },
    Ligne {
        #[serde(default)]
        libelle: String,
        #[serde(default)]
        valeur: String,
    },
    Cases {
        cases: Vec<Case>,
    },
    Texte {
        texte: String,
        #[serde(default)]
        taille: Option<f32>,
        #[serde(default)]
        couleur: Option<String>,
    },
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Ligne {
    pub libelle: String,
    pub valeur: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Case {
    pub valeur: String,
    pub libelle: String,
}

fn cent() -> f64 {
    100.0
}

// ================= Exécution =================

/// Lit le JSON d'un plugin. Bloquant : à appeler depuis un thread de fond.
pub fn executer(source: &Source) -> Result<Contenu, String> {
    let texte = match source {
        Source::Erreur(e) => return Err(e.clone()),
        Source::Url { url, entetes } => {
            let mut req = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .map_err(|e| e.to_string())?
                .get(url);
            for (k, v) in entetes {
                req = req.header(k, v);
            }
            req.send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.text())
                .map_err(|e| format!("URL : {e}"))?
        }
        Source::Commande(ligne) => {
            if ligne.trim().is_empty() {
                return Err("aucune commande".into());
            }
            #[cfg(windows)]
            let cmd = {
                let mut c = Command::new("cmd");
                c.args(["/C", ligne]);
                c
            };
            #[cfg(not(windows))]
            let cmd = {
                let mut c = Command::new("sh");
                c.args(["-c", ligne]);
                c
            };
            lancer(cmd)?
        }
        Source::PowerShell {
            script,
            dossier,
            env,
        } => {
            let programme = if cfg!(windows) { "powershell" } else { "pwsh" };
            let mut c = Command::new(programme);
            c.args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(script)
            .current_dir(dossier)
            .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
            lancer(c)?
        }
    };
    let contenu: Contenu =
        serde_json::from_str(texte.trim()).map_err(|e| format!("JSON invalide : {e}"))?;
    match &contenu.erreur {
        Some(e) if !e.is_empty() => Err(e.clone()),
        _ => Ok(contenu),
    }
}

/// Lance un programme et renvoie sa sortie standard (délai maximum 15 s).
fn lancer(mut cmd: Command) -> Result<String, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW : pas de console qui clignote
    }
    let mut enfant = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("lancement impossible : {e}"))?;

    // Délai maximum de 15 s.
    let debut = Instant::now();
    loop {
        match enfant.try_wait() {
            Ok(Some(statut)) => {
                let mut octets = Vec::new();
                if let Some(mut o) = enfant.stdout.take() {
                    let _ = o.read_to_end(&mut octets);
                }
                // Tolère une sortie qui n'est pas en UTF-8 (anciennes consoles Windows).
                let sortie = String::from_utf8_lossy(&octets)
                    .trim_start_matches('\u{feff}')
                    .to_string();
                if !statut.success() {
                    let mut err = String::new();
                    if let Some(mut e) = enfant.stderr.take() {
                        let _ = e.read_to_string(&mut err);
                    }
                    let detail = err.lines().next().unwrap_or("").trim().to_string();
                    return Err(format!("commande en échec ({statut}) {detail}"));
                }
                return Ok(sortie);
            }
            Ok(None) if debut.elapsed() > Duration::from_secs(15) => {
                let _ = enfant.kill();
                return Err("commande trop longue (plus de 15 s)".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

// ================= Dessin =================

pub fn couleur(nom: Option<&str>, accent: Color32) -> Color32 {
    match nom.unwrap_or("accent").trim().to_lowercase().as_str() {
        "vert" | "green" => VERT,
        "orange" | "jaune" | "yellow" => ORANGE,
        "rouge" | "red" => Color32::from_rgb(225, 85, 85),
        "bleu" | "blue" => Color32::from_rgb(80, 140, 230),
        "gris" | "grey" | "gray" => TEXTE_FAIBLE,
        hex if hex.starts_with('#') && hex.len() == 7 => {
            let v = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(128);
            Color32::from_rgb(v(1), v(3), v(5))
        }
        _ => accent,
    }
}

fn hauteur_element(e: &Element) -> f32 {
    match e {
        Element::Cercle { lignes, .. } => (lignes.len() as f32 * 20.0).max(70.0) + 6.0,
        Element::Barre { .. } => 34.0,
        Element::Ligne { .. } => 22.0,
        Element::Cases { .. } => 44.0,
        Element::Texte { taille, .. } => taille.unwrap_or(14.0) + 10.0,
    }
}

pub fn hauteur(c: &Contenu) -> f32 {
    c.elements.iter().map(hauteur_element).sum::<f32>() + 8.0
}

/// Dessine les éléments dans `zone`, de haut en bas.
pub fn dessiner(painter: &Painter, zone: Rect, c: &Contenu, accent: Color32) {
    let mut y = zone.top();
    let (x0, l) = (zone.left() + 12.0, zone.width() - 24.0);
    for e in &c.elements {
        let h = hauteur_element(e);
        match e {
            Element::Cercle {
                valeur,
                max,
                texte: t,
                couleur: col,
                lignes,
            } => {
                let frac = (*valeur / max.max(f64::EPSILON)).clamp(0.0, 1.0) as f32;
                let centre = pos2(x0 + 32.0, y + 36.0);
                let libelle = t
                    .clone()
                    .unwrap_or_else(|| format!("{:.0} %", frac * 100.0));
                anneau(
                    painter,
                    centre,
                    30.0,
                    6.0,
                    frac,
                    couleur(col.as_deref(), accent),
                    &libelle,
                    13.0,
                );
                for (i, li) in lignes.iter().enumerate() {
                    let ly = y + 8.0 + i as f32 * 20.0;
                    texte(
                        painter,
                        pos2(x0 + 80.0, ly),
                        Align2::LEFT_TOP,
                        &li.libelle,
                        12.5,
                        TEXTE_DOUX,
                        l / 2.0,
                    );
                    texte(
                        painter,
                        pos2(x0 + l, ly),
                        Align2::RIGHT_TOP,
                        &li.valeur,
                        12.5,
                        TEXTE,
                        l / 2.0 - 80.0,
                    );
                }
            }
            Element::Barre {
                libelle,
                valeur,
                max,
                texte: t,
                couleur: col,
            } => {
                let frac = (*valeur / max.max(f64::EPSILON)).clamp(0.0, 1.0) as f32;
                texte(
                    painter,
                    pos2(x0, y + 2.0),
                    Align2::LEFT_TOP,
                    libelle,
                    12.5,
                    TEXTE_DOUX,
                    l * 0.7,
                );
                let t = t
                    .clone()
                    .unwrap_or_else(|| format!("{:.0} %", frac * 100.0));
                texte(
                    painter,
                    pos2(x0 + l, y + 2.0),
                    Align2::RIGHT_TOP,
                    &t,
                    12.5,
                    TEXTE,
                    l * 0.3,
                );
                barre(
                    painter,
                    Rect::from_min_size(pos2(x0, y + 21.0), vec2(l, 6.0)),
                    frac,
                    couleur(col.as_deref(), accent),
                );
            }
            Element::Ligne { libelle, valeur } => {
                texte(
                    painter,
                    pos2(x0, y + 3.0),
                    Align2::LEFT_TOP,
                    libelle,
                    12.5,
                    TEXTE_DOUX,
                    l * 0.5,
                );
                texte(
                    painter,
                    pos2(x0 + l, y + 3.0),
                    Align2::RIGHT_TOP,
                    valeur,
                    12.5,
                    TEXTE,
                    l * 0.5,
                );
            }
            Element::Cases { cases } => {
                let n = cases.len().max(1) as f32;
                let lc = (l - 6.0 * (n - 1.0)) / n;
                for (i, cs) in cases.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(x0 + i as f32 * (lc + 6.0), y + 2.0),
                        vec2(lc, 38.0),
                    );
                    painter.rect_filled(r, CornerRadius::same(4), fond_case());
                    texte(
                        painter,
                        pos2(r.center().x, r.top() + 5.0),
                        Align2::CENTER_TOP,
                        &cs.valeur,
                        12.5,
                        TEXTE_DOUX,
                        lc - 8.0,
                    );
                    texte(
                        painter,
                        pos2(r.center().x, r.top() + 21.0),
                        Align2::CENTER_TOP,
                        &cs.libelle,
                        11.0,
                        TEXTE,
                        lc - 8.0,
                    );
                }
            }
            Element::Texte {
                texte: t,
                taille,
                couleur: col,
            } => {
                let c = col
                    .as_deref()
                    .map(|n| couleur(Some(n), accent))
                    .unwrap_or(TEXTE);
                texte(
                    painter,
                    pos2(x0, y + 4.0),
                    Align2::LEFT_TOP,
                    t,
                    taille.unwrap_or(14.0),
                    c,
                    l,
                );
            }
        }
        y += h;
    }
}
