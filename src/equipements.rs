//! Équipements externes : les appareils du réseau que Proxmox ne connaît pas
//! (Raspberry Pi, NAS, box…). On vérifie qu'ils répondent et, si Glances y est
//! installé, on lit leurs mesures (processeur, mémoire, disque, température).

use crate::config::Equipement;
use crate::worker::Evenement;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Port par défaut de l'API de Glances.
pub const PORT_GLANCES: u16 = 61208;
const INTERVALLE: Duration = Duration::from_secs(10);
/// Versions de l'API de Glances, de la plus répandue à la plus récente.
const VERSIONS_API: [u8; 3] = [4, 3, 5];

#[derive(Debug, Clone, Default)]
pub struct Etat {
    pub en_ligne: bool,
    /// `None` si les mesures ne sont pas demandées ou si l'appareil est éteint.
    pub mesures: Option<Result<Mesures, String>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesures {
    /// Pourcentages, de 0 à 100.
    pub cpu: Option<f64>,
    pub memoire: Option<f64>,
    pub disque: Option<f64>,
    /// En °C.
    pub temperature: Option<f64>,
    pub charge: Option<f64>,
    pub uptime_s: Option<u64>,
}

/// Nom d'hôte ou IP sans ce qu'on colle souvent avec (`http://`, `/`…).
pub fn hote_propre(hote: &str) -> &str {
    let h = hote.trim();
    let h = h.split_once("://").map_or(h, |(_, reste)| reste);
    h.split('/').next().unwrap_or("").trim()
}

/// Un hôte qui commence par « - » serait pris pour une option par `ping` et `ssh`.
pub fn hote_valide(hote: &str) -> bool {
    let h = hote_propre(hote);
    !h.is_empty() && !h.starts_with('-') && !h.contains(char::is_whitespace)
}

// ================= Surveillance =================

/// Planifie la lecture des équipements, chacun dans son propre thread : un
/// appareil éteint ne ralentit ni Proxmox ni les autres.
pub struct Surveillance {
    liste: Vec<Equipement>,
    prochains: HashMap<u32, Instant>,
    en_cours: Arc<Mutex<HashSet<u32>>>,
}

impl Surveillance {
    pub fn new(liste: Vec<Equipement>) -> Self {
        Self {
            liste,
            prochains: HashMap::new(),
            en_cours: Arc::default(),
        }
    }

    pub fn configurer(&mut self, liste: Vec<Equipement>) {
        self.liste = liste;
        self.tout_relire();
    }

    pub fn tout_relire(&mut self) {
        self.prochains.clear();
    }

    pub fn relire(&mut self, id: u32) {
        self.prochains.remove(&id);
    }

    /// Prochaine lecture à faire, s'il y a des équipements.
    pub fn echeance(&self) -> Option<Instant> {
        let maintenant = Instant::now();
        self.liste
            .iter()
            .map(|e| *self.prochains.get(&e.id).unwrap_or(&maintenant))
            .min()
    }

    pub fn lancer_dus(
        &mut self,
        tx: &Sender<Evenement>,
        repeindre: &Arc<impl Fn() + Send + Sync + 'static>,
    ) {
        let maintenant = Instant::now();
        for e in &self.liste {
            if self.prochains.get(&e.id).is_some_and(|t| maintenant < *t) {
                continue;
            }
            if !self.en_cours.lock().unwrap().insert(e.id) {
                // Encore en cours : on repasse dans une seconde.
                self.prochains
                    .insert(e.id, maintenant + Duration::from_secs(1));
                continue;
            }
            self.prochains.insert(e.id, maintenant + INTERVALLE);
            let (e, tx, en_cours, repeindre) = (
                e.clone(),
                tx.clone(),
                self.en_cours.clone(),
                repeindre.clone(),
            );
            std::thread::spawn(move || {
                let etat = lire(&e);
                en_cours.lock().unwrap().remove(&e.id);
                let _ = tx.send(Evenement::Equipement(e.id, etat));
                repeindre();
            });
        }
    }
}

/// Bloquant : à appeler depuis un thread de fond.
fn lire(e: &Equipement) -> Etat {
    if !hote_valide(&e.hote) {
        return Etat::default();
    }
    let hote = hote_propre(&e.hote);
    if e.mesures {
        let mesures = lire_glances(hote, e.mesures_port);
        // Glances a répondu : pas besoin d'autre vérification.
        let en_ligne = mesures.is_ok() || repond(hote, e);
        return Etat {
            en_ligne,
            mesures: en_ligne.then_some(mesures),
        };
    }
    Etat {
        en_ligne: repond(hote, e),
        mesures: None,
    }
}

/// Ping d'abord ; sinon essai de connexion, car certains appareils ignorent le
/// ping. Le port SSH vient en dernier pour ne pas remplir les journaux de l'appareil.
fn repond(hote: &str, e: &Equipement) -> bool {
    if ping(hote) {
        return true;
    }
    let port_lien = e
        .liens
        .first()
        .and_then(|l| reqwest::Url::parse(l.url.trim()).ok())
        .filter(|u| u.host_str() == Some(hote))
        .and_then(|u| u.port_or_known_default());
    let port_ssh = if e.ssh_port == 0 { 22 } else { e.ssh_port };
    port_lien
        .into_iter()
        .chain([port_ssh])
        .any(|p| port_repond(hote, p))
}

fn ping(hote: &str) -> bool {
    let mut cmd = Command::new("ping");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        cmd.args(["-4", "-n", "1", "-w", "1500", hote]);
    }
    #[cfg(not(windows))]
    cmd.args(["-c", "1", "-W", "2", hote]);
    // Windows renvoie un succès même pour « hôte inaccessible » : seule une
    // vraie réponse contient un TTL, quelle que soit la langue.
    cmd.output().is_ok_and(|s| {
        String::from_utf8_lossy(&s.stdout)
            .to_lowercase()
            .contains("ttl=")
    })
}

/// Une connexion refusée prouve aussi que l'appareil est allumé.
fn port_repond(hote: &str, port: u16) -> bool {
    let Ok(adresses) = (hote, port).to_socket_addrs() else {
        return false;
    };
    adresses.take(2).any(
        |a| match TcpStream::connect_timeout(&a, Duration::from_millis(2500)) {
            Ok(_) => true,
            Err(e) => e.kind() == std::io::ErrorKind::ConnectionRefused,
        },
    )
}

// ================= Glances =================

fn lire_glances(hote: &str, port: u16) -> Result<Mesures, String> {
    let port = if port == 0 { PORT_GLANCES } else { port };
    let http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| e.to_string())?;
    let hote = if hote.contains(':') && !hote.starts_with('[') {
        format!("[{hote}]")
    } else {
        hote.to_string()
    };
    for version in VERSIONS_API {
        let base = format!("http://{hote}:{port}/api/{version}");
        let rep = http
            .get(format!("{base}/cpu"))
            .send()
            .map_err(|_| format!("Glances ne répond pas sur le port {port}"))?;
        match rep.status().as_u16() {
            404 => continue, // autre version de Glances
            401 | 403 => return Err("Glances demande un mot de passe".into()),
            _ => {}
        }
        let cpu: Value = rep
            .error_for_status()
            .and_then(|r| r.json())
            .map_err(|_| format!("réponse inattendue sur le port {port}"))?;
        // Les autres mesures sont facultatives : tous les appareils ne les ont pas.
        let get = |nom: &str| -> Value {
            http.get(format!("{base}/{nom}"))
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.json())
                .unwrap_or(Value::Null)
        };
        return Ok(Mesures {
            cpu: cpu["total"].as_f64(),
            memoire: get("mem")["percent"].as_f64(),
            disque: disque(&get("fs")),
            temperature: temperature(&get("sensors")),
            charge: get("load")["min1"].as_f64(),
            uptime_s: uptime(&get("uptime")),
        });
    }
    Err(format!("pas de Glances sur le port {port}"))
}

/// Liste directe (API 3 et 4) ou rangée dans `data` (API 5).
fn liste(v: &Value) -> &[Value] {
    v.as_array()
        .or_else(|| v["data"].as_array())
        .map_or(&[], Vec::as_slice)
}

/// Remplissage du disque système, sinon du plus gros disque.
fn disque(v: &Value) -> Option<f64> {
    let l = liste(v);
    l.iter()
        .find(|d| d["mnt_point"] == "/")
        .or_else(|| l.iter().max_by_key(|d| d["size"].as_u64().unwrap_or(0)))?["percent"]
        .as_f64()
}

/// Température du processeur, sinon la première température trouvée.
fn temperature(v: &Value) -> Option<f64> {
    let temperatures: Vec<(String, f64)> = liste(v)
        .iter()
        .filter(|s| s["unit"] == "C")
        .filter_map(|s| {
            let nom = s["label"].as_str().unwrap_or("").to_lowercase();
            Some((nom, s["value"].as_f64()?))
        })
        .collect();
    temperatures
        .iter()
        .find(|(nom, _)| {
            ["cpu", "package", "core", "soc", "tctl"]
                .iter()
                .any(|m| nom.contains(m))
        })
        .or(temperatures.first())
        .map(|(_, t)| *t)
}

/// `{"seconds": 249}` (API 5) ou `"3 days, 2:15:11"` (API 3 et 4).
fn uptime(v: &Value) -> Option<u64> {
    if let Some(s) = v["seconds"].as_f64() {
        return Some(s as u64);
    }
    let texte = v.as_str()?;
    let (jours, heures) = match texte.split_once(", ") {
        Some((j, h)) => (j.split(' ').next()?.parse::<u64>().ok()?, h),
        None => (0, texte),
    };
    let mut secondes = 0;
    for partie in heures.split(':') {
        secondes = secondes * 60 + partie.split('.').next()?.trim().parse::<u64>().ok()?;
    }
    Some(jours * 86400 + secondes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hotes() {
        assert_eq!(hote_propre(" http://192.168.1.20/admin "), "192.168.1.20");
        assert_eq!(hote_propre("raspberrypi.local"), "raspberrypi.local");
        assert!(hote_valide("192.168.1.20"));
        assert!(!hote_valide(""));
        assert!(!hote_valide("-oProxyCommand=x"));
        assert!(!hote_valide("a b"));
    }

    #[test]
    fn durees() {
        assert_eq!(uptime(&json!("0:02:46")), Some(166));
        assert_eq!(uptime(&json!("1 day, 1:00:00")), Some(90_000));
        assert_eq!(uptime(&json!("3 days, 2:15:11")), Some(267_311));
        assert_eq!(uptime(&json!({"seconds": 249})), Some(249));
        assert_eq!(uptime(&Value::Null), None);
    }

    #[test]
    fn disques() {
        let l = json!([
            {"mnt_point": "/boot/firmware", "size": 500, "percent": 15.0},
            {"mnt_point": "/", "size": 300, "percent": 42.5}
        ]);
        assert_eq!(disque(&l), Some(42.5));
        assert_eq!(disque(&json!({ "data": l })), Some(42.5));
        let windows = json!([
            {"mnt_point": "C:\\", "size": 900, "percent": 60.0},
            {"mnt_point": "D:\\", "size": 100, "percent": 5.0}
        ]);
        assert_eq!(disque(&windows), Some(60.0));
        assert_eq!(disque(&json!([])), None);
    }

    #[test]
    fn temperatures() {
        let l = json!([
            {"label": "fan1", "value": 3000, "unit": "R"},
            {"label": "rp1_adc 0", "value": 55.1, "unit": "C"},
            {"label": "cpu_thermal 0", "value": 48.3, "unit": "C"}
        ]);
        assert_eq!(temperature(&l), Some(48.3));
        assert_eq!(temperature(&json!({"data": []})), None);
    }
}
