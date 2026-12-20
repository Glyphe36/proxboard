//! Client minimal pour l'API REST de Proxmox VE.

use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Clone, Deserialize)]
struct Reponse<T> {
    data: T,
}

/// Une ressource renvoyée par `/cluster/resources`.
#[derive(Debug, Clone, Deserialize)]
pub struct Ressource {
    #[serde(rename = "type")]
    pub genre: String, // "qemu", "lxc", "node", "storage"…
    #[serde(default)]
    pub vmid: Option<u32>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub node: Option<String>,
    #[serde(default)]
    pub storage: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub cpu: Option<f64>,
    #[serde(default)]
    pub maxcpu: Option<f64>,
    #[serde(default)]
    pub netin: Option<u64>,
    #[serde(default)]
    pub netout: Option<u64>,
    #[serde(default)]
    pub mem: Option<u64>,
    #[serde(default)]
    pub maxmem: Option<u64>,
    #[serde(default)]
    pub disk: Option<u64>,
    #[serde(default)]
    pub maxdisk: Option<u64>,
    #[serde(default)]
    pub uptime: Option<u64>,
    #[serde(default)]
    pub template: Option<u8>,
}

impl Ressource {
    pub fn est_invite(&self) -> bool {
        (self.genre == "qemu" || self.genre == "lxc") && self.template.unwrap_or(0) == 0
    }
    pub fn en_marche(&self) -> bool {
        self.status.as_deref() == Some("running")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Demarrer,
    Arreter,
    Redemarrer,
}

impl Action {
    fn chemin(self) -> &'static str {
        match self {
            Action::Demarrer => "start",
            Action::Arreter => "shutdown", // arrêt propre, jamais « stop » forcé
            Action::Redemarrer => "reboot",
        }
    }
    pub fn libelle(self) -> &'static str {
        match self {
            Action::Demarrer => "démarrer",
            Action::Arreter => "arrêter",
            Action::Redemarrer => "redémarrer",
        }
    }
}

/// Message d'erreur quand le serveur ne répond pas (repéré par l'interface).
pub const INJOIGNABLE: &str = "Serveur injoignable (éteint ou hors réseau ?)";

pub struct Client {
    http: reqwest::blocking::Client,
    url: String,
    noeud: String,
    autorisation: String,
}

impl Client {
    pub fn new(
        url: &str,
        noeud: &str,
        jeton_id: &str,
        secret: &str,
        certificat_ca: &str,
    ) -> Result<Self, String> {
        let mut builder = reqwest::blocking::Client::builder().timeout(Duration::from_secs(5));
        if !certificat_ca.trim().is_empty() {
            let pem = std::fs::read(certificat_ca.trim())
                .map_err(|e| format!("Certificat CA illisible : {e}"))?;
            let cert = reqwest::Certificate::from_pem(&pem)
                .map_err(|e| format!("Certificat CA invalide : {e}"))?;
            builder = builder.add_root_certificate(cert);
        }
        Ok(Self {
            http: builder.build().map_err(|e| e.to_string())?,
            url: url.trim_end_matches('/').to_string(),
            noeud: noeud.to_string(),
            autorisation: format!("PVEAPIToken={jeton_id}={secret}"),
        })
    }

    fn get<T: for<'de> Deserialize<'de>>(&self, chemin: &str) -> Result<T, String> {
        let rep = self
            .http
            .get(format!("{}/api2/json{chemin}", self.url))
            .header("Authorization", &self.autorisation)
            .send()
            .map_err(erreur_reseau)?;
        verifier(&rep)?;
        rep.json::<Reponse<T>>()
            .map(|r| r.data)
            .map_err(|e| e.to_string())
    }

    pub fn ressources(&self) -> Result<Vec<Ressource>, String> {
        self.get("/cluster/resources")
    }

    pub fn noeud(&self) -> Result<InfoNoeud, String> {
        let st: StatutNoeud = self.get(&format!("/nodes/{}/status", self.noeud))?;
        let rrd: Vec<PointRrd> = self.get(&format!(
            "/nodes/{}/rrddata?timeframe=hour&cf=AVERAGE",
            self.noeud
        ))?;
        let dernier = rrd.iter().rev().find(|p| p.netin.is_some());
        let max = |f: fn(&PointRrd) -> Option<f64>| rrd.iter().filter_map(f).fold(0.0, f64::max);
        Ok(InfoNoeud {
            modele_cpu: st.cpuinfo.model,
            reseau_entree: dernier.and_then(|p| p.netin).unwrap_or(0.0),
            reseau_sortie: dernier.and_then(|p| p.netout).unwrap_or(0.0),
            reseau_entree_max: max(|p| p.netin),
            reseau_sortie_max: max(|p| p.netout),
        })
    }

    /// Détails d'une machine pour la tuile dépliée : historique de la
    /// dernière heure, système, cœurs et adresses IP (conteneurs).
    pub fn details(&self, genre: &str, vmid: u32) -> Result<DetailsInvite, String> {
        let base = format!("/nodes/{}/{genre}/{vmid}", self.noeud);
        let points: Vec<PointRrd> =
            self.get(&format!("{base}/rrddata?timeframe=hour&cf=AVERAGE"))?;
        let config: serde_json::Value = self.get(&format!("{base}/config")).unwrap_or_default();
        let mut ips = Vec::new();
        if genre == "lxc" {
            let interfaces: Vec<serde_json::Value> =
                self.get(&format!("{base}/interfaces")).unwrap_or_default();
            for i in interfaces {
                if i["name"] == "lo" {
                    continue;
                }
                if let Some(ip) = i["inet"].as_str() {
                    ips.push(ip.split('/').next().unwrap_or(ip).to_string());
                }
            }
        }
        Ok(DetailsInvite {
            systeme: config["ostype"].as_str().unwrap_or("").to_string(),
            ips,
            historique: points
                .into_iter()
                .filter(|p| p.cpu.is_some())
                .map(|p| PointHistorique {
                    cpu: p.cpu.unwrap_or(0.0),
                    mem: p.mem.unwrap_or(0.0) / p.maxmem.unwrap_or(1.0).max(1.0),
                    netin: p.netin.unwrap_or(0.0),
                    netout: p.netout.unwrap_or(0.0),
                })
                .collect(),
        })
    }

    /// Éteindre (`shutdown`) ou redémarrer (`reboot`) le nœud.
    /// Nécessite le droit `Sys.PowerMgmt` sur `/nodes/<nœud>`.
    pub fn alimentation_noeud(&self, commande: &str) -> Result<(), String> {
        let rep = self
            .http
            .post(format!(
                "{}/api2/json/nodes/{}/status",
                self.url, self.noeud
            ))
            .header("Authorization", &self.autorisation)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(format!("command={commande}"))
            .send()
            .map_err(erreur_reseau)?;
        verifier(&rep)
    }

    pub fn action(&self, genre: &str, vmid: u32, action: Action) -> Result<(), String> {
        let rep = self
            .http
            .post(format!(
                "{}/api2/json/nodes/{}/{genre}/{vmid}/status/{}",
                self.url,
                self.noeud,
                action.chemin()
            ))
            .header("Authorization", &self.autorisation)
            .send()
            .map_err(erreur_reseau)?;
        verifier(&rep)
    }
}

fn verifier(rep: &reqwest::blocking::Response) -> Result<(), String> {
    match rep.status().as_u16() {
        200..=299 => Ok(()),
        401 => Err("401 : jeton refusé (identifiant ou secret incorrect)".into()),
        403 => Err("403 : droit manquant pour ce jeton".into()),
        code => Err(format!("Erreur HTTP {code}")),
    }
}

fn erreur_reseau(e: reqwest::Error) -> String {
    if e.is_timeout() || e.is_connect() {
        INJOIGNABLE.into()
    } else {
        format!("Erreur réseau : {e}")
    }
}

#[derive(Debug, Clone, Default)]
pub struct InfoNoeud {
    pub modele_cpu: String,
    /// Octets par seconde (moyenne de la dernière minute).
    pub reseau_entree: f64,
    pub reseau_sortie: f64,
    /// Maximum de la dernière heure, pour les cercles du bandeau.
    pub reseau_entree_max: f64,
    pub reseau_sortie_max: f64,
}

#[derive(Debug, Clone, Default)]
pub struct DetailsInvite {
    /// `ostype` de Proxmox (l26, win11, debian…)
    pub systeme: String,
    pub ips: Vec<String>,
    pub historique: Vec<PointHistorique>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PointHistorique {
    /// Fraction de 0 à 1.
    pub cpu: f64,
    pub mem: f64,
    /// Octets par seconde.
    pub netin: f64,
    pub netout: f64,
}

#[derive(Debug, Deserialize)]
struct StatutNoeud {
    #[serde(default)]
    cpuinfo: InfoCpu,
}

#[derive(Debug, Default, Deserialize)]
struct InfoCpu {
    #[serde(default)]
    model: String,
}

#[derive(Debug, Deserialize)]
struct PointRrd {
    #[serde(default)]
    netin: Option<f64>,
    #[serde(default)]
    netout: Option<f64>,
    #[serde(default)]
    cpu: Option<f64>,
    #[serde(default)]
    mem: Option<f64>,
    #[serde(default)]
    maxmem: Option<f64>,
}
