//! Statistiques propres aux services (Immich, Pi-hole).
//! Chaque widget renvoie une liste de cases (valeur, libellé).

use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

pub type Stats = Vec<(String, String)>;

pub struct ConfigWidget {
    pub vmid: u32,
    pub genre: String,
    pub url: String,
    pub secret: String,
}

pub struct Widgets {
    http: reqwest::blocking::Client,
    /// Sessions Pi-hole (sid) réutilisées entre deux rafraîchissements.
    sessions_pihole: HashMap<u32, String>,
}

impl Widgets {
    pub fn new() -> Self {
        Self {
            http: reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .expect("client HTTP"),
            sessions_pihole: HashMap::new(),
        }
    }

    pub fn lire(&mut self, w: &ConfigWidget) -> Result<Stats, String> {
        if w.secret.is_empty() {
            return Err("clé du widget manquante".into());
        }
        match w.genre.as_str() {
            "immich" => self.immich(w),
            "pihole" => self.pihole(w),
            autre => Err(format!("type de widget inconnu : {autre}")),
        }
    }

    /// Immich : `GET /api/server/statistics` avec une clé API d'administrateur.
    fn immich(&self, w: &ConfigWidget) -> Result<Stats, String> {
        let v: Value = self
            .http
            .get(format!(
                "{}/api/server/statistics",
                w.url.trim_end_matches('/')
            ))
            .header("x-api-key", &w.secret)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("Immich : {e}"))?
            .json()
            .map_err(|e| format!("Immich : {e}"))?;
        Ok(vec![
            (nombre(&v["photos"]), "PHOTOS".into()),
            (nombre(&v["videos"]), "VIDÉOS".into()),
            (taille(v["usage"].as_f64().unwrap_or(0.0)), "UTILISÉ".into()),
        ])
    }

    /// Pi-hole v6 : authentification par mot de passe d'application, puis
    /// `GET /api/stats/summary`.
    fn pihole(&mut self, w: &ConfigWidget) -> Result<Stats, String> {
        let base = w.url.trim_end_matches('/').to_string();
        for tentative in 0..2 {
            let sid = match self.sessions_pihole.get(&w.vmid) {
                Some(sid) if tentative == 0 => sid.clone(),
                _ => {
                    let sid = self.pihole_connexion(&base, &w.secret)?;
                    self.sessions_pihole.insert(w.vmid, sid.clone());
                    sid
                }
            };
            let rep = self
                .http
                .get(format!("{base}/api/stats/summary"))
                .header("sid", &sid)
                .send()
                .map_err(|e| format!("Pi-hole : {e}"))?;
            if rep.status().as_u16() == 401 {
                self.sessions_pihole.remove(&w.vmid);
                continue; // session expirée : on se reconnecte une fois
            }
            let v: Value = rep
                .error_for_status()
                .and_then(|r| r.json())
                .map_err(|e| format!("Pi-hole : {e}"))?;
            let q = &v["queries"];
            return Ok(vec![
                (nombre(&q["total"]), "REQUÊTES".into()),
                (nombre(&q["blocked"]), "BLOQUÉES".into()),
                (
                    format!("{:.1} %", q["percent_blocked"].as_f64().unwrap_or(0.0)),
                    "TAUX".into(),
                ),
            ]);
        }
        Err("Pi-hole : authentification refusée".into())
    }

    fn pihole_connexion(&self, base: &str, mot_de_passe: &str) -> Result<String, String> {
        let v: Value = self
            .http
            .post(format!("{base}/api/auth"))
            .json(&serde_json::json!({ "password": mot_de_passe }))
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.json())
            .map_err(|e| format!("Pi-hole : {e}"))?;
        v["session"]["sid"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "Pi-hole : mot de passe refusé".into())
    }
}

fn nombre(v: &Value) -> String {
    let n = v.as_u64().unwrap_or(0);
    // Séparateur de milliers à la française : 47 559
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

pub fn taille(octets: f64) -> String {
    const UNITES: [&str; 5] = ["o", "Ko", "Mo", "Go", "To"];
    let mut v = octets;
    let mut i = 0;
    while v >= 1024.0 && i < UNITES.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{v:.0} {}", UNITES[i])
    } else {
        format!("{v:.1} {}", UNITES[i])
    }
}
