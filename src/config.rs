//! Configuration de l'application, enregistrée dans `config.toml`.
//! Le secret du jeton n'est JAMAIS stocké ici : il va dans le
//! Gestionnaire d'identification Windows (voir `secret.rs`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub serveur: Serveur,
    /// Réglages par machine (liens, SSH, groupe…), repérés par leur VMID.
    #[serde(rename = "machine")]
    pub machines: Vec<Machine>,
    /// Tuiles personnalisées alimentées par du JSON.
    #[serde(rename = "plugin")]
    pub plugins: Vec<Plugin>,
    /// Appareils du réseau hors Proxmox (Raspberry Pi, NAS, box…).
    #[serde(rename = "equipement")]
    pub equipements: Vec<Equipement>,
}

pub const GROUPE_EQUIPEMENTS: &str = "Équipements externes";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Equipement {
    /// Identifiant interne (unique).
    pub id: u32,
    pub nom: String,
    pub description: String,
    /// Même format que l'icône des machines. Vide = devinée à partir du nom.
    pub icone: String,
    pub groupe: String,
    pub ordre: i32,
    /// Adresse IP ou nom d'hôte.
    pub hote: String,
    /// Utilisateur SSH (sinon l'utilisateur par défaut).
    pub ssh_utilisateur: String,
    /// Port SSH (0 = 22).
    pub ssh_port: u16,
    /// Adresse MAC pour le réveil Wake-on-LAN (facultative).
    pub mac: String,
    /// Lire les mesures de Glances (processeur, mémoire, disque, température).
    pub mesures: bool,
    pub mesures_port: u16,
    pub liens: Vec<Lien>,
}

impl Default for Equipement {
    fn default() -> Self {
        Self {
            id: 0,
            nom: String::new(),
            description: String::new(),
            icone: String::new(),
            groupe: GROUPE_EQUIPEMENTS.into(),
            ordre: 0,
            hote: String::new(),
            ssh_utilisateur: String::new(),
            ssh_port: 0,
            mac: String::new(),
            mesures: false,
            mesures_port: crate::equipements::PORT_GLANCES,
            liens: Vec::new(),
        }
    }
}

impl Equipement {
    pub fn groupe(&self) -> &str {
        if self.groupe.trim().is_empty() {
            GROUPE_EQUIPEMENTS
        } else {
            &self.groupe
        }
    }

    /// Nom affiché : le nom choisi, sinon l'adresse.
    pub fn nom_affiche(&self) -> &str {
        if self.nom.trim().is_empty() {
            crate::equipements::hote_propre(&self.hote)
        } else {
            &self.nom
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Plugin {
    /// Identifiant interne (unique).
    pub id: u32,
    pub nom: String,
    /// Même format que l'icône des machines.
    pub icone: String,
    pub groupe: String,
    pub ordre: i32,
    /// `url` (GET qui renvoie du JSON) ou `commande` (sortie JSON d'un script).
    pub source: String,
    pub url: String,
    /// Ex. `powershell -NoProfile -ExecutionPolicy Bypass -File C:\plugins\onduleur.ps1`
    pub commande: String,
    pub intervalle_s: u64,
    /// Identifiant du paquet (dossier `plugins\<id>\` avec `plugin.json`).
    /// Vide = plugin manuel (commande ou URL saisie à la main).
    pub paquet: String,
    /// Valeurs des paramètres du manifeste (hors secrets, rangés dans le
    /// Gestionnaire d'identification).
    pub parametres: BTreeMap<String, String>,
}

impl Default for Plugin {
    fn default() -> Self {
        Self {
            id: 0,
            nom: "Nouveau plugin".into(),
            icone: String::new(),
            groupe: "Plugins".into(),
            ordre: 0,
            source: "commande".into(),
            url: String::new(),
            commande: String::new(),
            intervalle_s: 30,
            paquet: String::new(),
            parametres: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Serveur {
    /// Titre affiché en haut à gauche et dans la barre de la fenêtre.
    pub titre: String,
    /// Logo : chemin d'une image, URL ou nom dashboard-icons. Vide = 🏠.
    /// Un fichier local sert aussi d'icône à la fenêtre.
    pub logo: String,
    /// Ex. `https://192.168.1.10:8006`
    pub url: String,
    /// Nom du nœud Proxmox, ex. `pve`
    pub noeud: String,
    /// Identifiant du jeton, ex. `proxboard@pve!app`
    pub jeton_id: String,
    /// Chemin vers `pve-root-ca.pem` (certificat racine de Proxmox).
    pub certificat_ca: String,
    /// Intervalle de rafraîchissement en secondes.
    pub rafraichissement_s: u64,
    /// Utilisateur SSH par défaut quand une machine n'en précise pas.
    pub ssh_utilisateur_defaut: String,
    /// Image de fond (PNG, JPEG ou WebP). Vide = fond uni.
    pub fond_image: String,
    /// Assombrissement du fond, de 0 (aucun) à 255 (noir).
    pub fond_assombrissement: u8,
    /// Flou du fond (0 = net).
    pub fond_flou: f32,
    /// Opacité des menus (clic droit) et des fenêtres, de 0 à 255.
    pub opacite_menus: u8,
    /// Couleur des barres et des cercles (R, V, B).
    pub couleur_accent: [u8; 3],
    /// Adresse MAC du nœud pour le réveil Wake-on-LAN (ex. `AA:BB:CC:DD:EE:FF`).
    pub mac_wol: String,
    /// Adresse de diffusion du paquet magique.
    pub broadcast_wol: String,
    /// Vérifier la mémoire avant de démarrer une machine.
    pub garde_memoire: bool,
    /// Bloquer le démarrage (sinon simple avertissement).
    pub garde_bloquer: bool,
    /// Mesurer le temps de réponse des services (premier lien de chaque machine).
    pub latence_services: bool,
    /// Dossier des plugins (vide = `plugins` à côté du projet ou de l'exécutable).
    pub dossier_plugins: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Machine {
    pub vmid: u32,
    /// Nom affiché (sinon le nom Proxmox).
    pub nom: String,
    /// Petite description sous le nom (ex. « Photos et vidéos »).
    pub description: String,
    /// Icône : nom dashboard-icons (ex. `immich`), URL d'une image, ou chemin local.
    /// Vide = devinée à partir du nom Proxmox.
    pub icone: String,
    /// Ordre d'affichage (plus petit = plus haut).
    pub ordre: i32,
    /// Groupe d'affichage (sinon « Machines virtuelles » ou « Conteneurs »).
    pub groupe: String,
    /// Adresse IP ou nom d'hôte, utilisé pour SSH.
    pub hote: String,
    /// Utilisateur SSH (sinon l'utilisateur par défaut).
    pub ssh_utilisateur: String,
    /// Port SSH (0 = 22).
    pub ssh_port: u16,
    pub liens: Vec<Lien>,
    /// Demande une confirmation avant arrêt ou redémarrage.
    pub critique: bool,
    /// Machine masquée du tableau de bord.
    pub masque: bool,
    /// Statistiques propres au service (Immich, Pi-hole…).
    pub widget: Option<Widget>,
    /// Notes libres affichées quand la tuile est dépliée (pas de mot de passe !).
    pub notes: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Widget {
    /// `immich` ou `pihole`
    #[serde(rename = "type")]
    pub genre: String,
    /// URL du service, ex. `http://192.168.1.20:2283`
    pub url: String,
}

pub const TYPES_WIDGET: [&str; 2] = ["immich", "pihole"];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Lien {
    pub nom: String,
    pub url: String,
}

impl Default for Serveur {
    fn default() -> Self {
        Self {
            titre: "Proxboard".into(),
            logo: String::new(),
            url: "https://192.168.1.10:8006".into(),
            noeud: "pve".into(),
            jeton_id: "proxboard@pve!app".into(),
            certificat_ca: String::new(),
            rafraichissement_s: 5,
            ssh_utilisateur_defaut: "root".into(),
            fond_image: String::new(),
            fond_assombrissement: 90,
            fond_flou: 0.0,
            opacite_menus: 235,
            couleur_accent: [46, 160, 67],
            mac_wol: String::new(),
            broadcast_wol: "255.255.255.255".into(),
            garde_memoire: true,
            garde_bloquer: false,
            latence_services: false,
            dossier_plugins: String::new(),
        }
    }
}

impl Config {
    pub fn chemin() -> PathBuf {
        directories::ProjectDirs::from("", "", "Proxboard")
            .map(|d| d.config_dir().join("config.toml"))
            .unwrap_or_else(|| PathBuf::from("config.toml"))
    }

    /// Ancien emplacement (avant le renommage en Proxboard).
    fn ancien_chemin() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "proxmox-dashboard")
            .map(|d| d.config_dir().join("config.toml"))
    }

    /// Charge la config, ou crée la config par défaut si elle n'existe pas.
    pub fn charger() -> Result<Self, String> {
        let chemin = Self::chemin();
        // Reprise de la config de l'ancien nom de l'appli, une seule fois.
        if !chemin.exists()
            && let Some(ancien) = Self::ancien_chemin().filter(|a| a.exists())
        {
            if let Some(dossier) = chemin.parent() {
                let _ = std::fs::create_dir_all(dossier);
            }
            let _ = std::fs::copy(ancien, &chemin);
        }
        match std::fs::read_to_string(&chemin) {
            Ok(texte) => toml::from_str(&texte)
                .map_err(|e| format!("config.toml invalide ({}) : {e}", chemin.display())),
            Err(_) => {
                let cfg = Self::default();
                cfg.enregistrer()?;
                Ok(cfg)
            }
        }
    }

    pub fn enregistrer(&self) -> Result<(), String> {
        let chemin = Self::chemin();
        if let Some(dossier) = chemin.parent() {
            std::fs::create_dir_all(dossier).map_err(|e| e.to_string())?;
        }
        let texte = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&chemin, texte).map_err(|e| e.to_string())
    }

    pub fn nouvel_id_plugin(&self) -> u32 {
        self.plugins.iter().map(|p| p.id).max().unwrap_or(0) + 1
    }

    pub fn nouvel_id_equipement(&self) -> u32 {
        self.equipements.iter().map(|e| e.id).max().unwrap_or(0) + 1
    }

    pub fn machine(&self, vmid: u32) -> Option<&Machine> {
        self.machines.iter().find(|m| m.vmid == vmid)
    }

    /// Renvoie la config de la machine, en la créant si besoin.
    pub fn machine_mut(&mut self, vmid: u32) -> &mut Machine {
        if let Some(i) = self.machines.iter().position(|m| m.vmid == vmid) {
            &mut self.machines[i]
        } else {
            self.machines.push(Machine {
                vmid,
                ..Default::default()
            });
            self.machines.last_mut().unwrap()
        }
    }
}

/// Enveloppe du fichier d'export (JSON, sans aucun secret).
#[derive(Debug, Serialize, Deserialize)]
pub struct Export {
    pub format: String,
    pub version: u32,
    pub config: Config,
}

pub const FORMAT_EXPORT: &str = "proxboard";
/// Format des exports faits avant le renommage.
const ANCIEN_FORMAT_EXPORT: &str = "proxmox-dashboard";

impl Config {
    pub fn exporter(&self, chemin: &std::path::Path) -> Result<(), String> {
        let e = Export {
            format: FORMAT_EXPORT.into(),
            version: 1,
            config: self.clone(),
        };
        let texte = serde_json::to_string_pretty(&e).map_err(|e| e.to_string())?;
        std::fs::write(chemin, texte).map_err(|e| e.to_string())
    }

    pub fn importer(chemin: &std::path::Path) -> Result<Self, String> {
        let texte = std::fs::read_to_string(chemin).map_err(|e| e.to_string())?;
        let e: Export =
            serde_json::from_str(&texte).map_err(|e| format!("Fichier invalide : {e}"))?;
        if e.format != FORMAT_EXPORT && e.format != ANCIEN_FORMAT_EXPORT {
            return Err("Ce fichier n'est pas un export de Proxboard".into());
        }
        Ok(e.config)
    }

    /// Garde une copie de la config actuelle (`config.toml.bak`) avant un import.
    pub fn sauvegarder_copie(&self) -> Result<(), String> {
        let chemin = Self::chemin().with_extension("toml.bak");
        let texte = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(chemin, texte).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancienne_config_sans_equipement() {
        let c: Config = toml::from_str("[[machine]]\nvmid = 107\n").unwrap();
        assert_eq!(c.machines.len(), 1);
        assert!(c.equipements.is_empty());
    }

    #[test]
    fn equipement_aller_retour() {
        let c = Config {
            equipements: vec![Equipement {
                id: 1,
                nom: "Raspberry Pi".into(),
                hote: "192.168.1.20".into(),
                mesures: true,
                liens: vec![Lien {
                    nom: "Web".into(),
                    url: "http://192.168.1.20".into(),
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let toml = toml::to_string_pretty(&c).unwrap();
        let relu: Config = toml::from_str(&toml).unwrap();
        let e = &relu.equipements[0];
        assert_eq!((e.id, e.nom.as_str(), e.mesures), (1, "Raspberry Pi", true));
        assert_eq!(e.mesures_port, 61208);
        assert_eq!(e.liens.len(), 1);
        assert_eq!(relu.nouvel_id_equipement(), 2);
    }
}
