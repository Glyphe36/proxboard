//! Thread de fond : interroge Proxmox, les services et les plugins sans
//! bloquer l'interface.

use crate::api::{Action, Client, DetailsInvite, INJOIGNABLE, InfoNoeud, Ressource};
use crate::config::Equipement;
use crate::equipements::{Etat, Surveillance};
use crate::plugins::{self, Contenu};
use crate::widgets::{ConfigWidget, Stats, Widgets};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Les widgets de services sont lus moins souvent que Proxmox.
const INTERVALLE_WIDGETS: Duration = Duration::from_secs(30);
/// Mesure du temps de réponse des services.
const INTERVALLE_LATENCE: Duration = Duration::from_secs(30);

pub struct Connexion {
    pub url: String,
    pub noeud: String,
    pub jeton_id: String,
    pub secret: String,
    pub certificat_ca: String,
    pub rafraichissement: Duration,
    pub widgets: Vec<ConfigWidget>,
    pub plugins: Vec<ExecPlugin>,
    /// (vmid, URL) des services dont on mesure le temps de réponse ; vide = désactivé.
    pub sondes: Vec<(u32, String)>,
    pub equipements: Vec<Equipement>,
}

#[derive(Clone)]
pub struct ExecPlugin {
    pub id: u32,
    pub source: crate::paquets::Source,
    pub intervalle: Duration,
}

pub enum Commande {
    Rafraichir,
    Action {
        genre: String,
        vmid: u32,
        nom: String,
        action: Action,
    },
    Reconfigurer(Connexion),
    /// Machines dépliées dont il faut lire les détails : (genre, vmid).
    Suivre(Vec<(String, u32)>),
    RafraichirPlugin(u32),
    RafraichirEquipement(u32),
    /// `shutdown` ou `reboot` du nœud.
    AlimentationNoeud(String),
}

pub enum Evenement {
    Ressources(Vec<Ressource>),
    Noeud(InfoNoeud),
    Widget(u32, Result<Stats, String>),
    Details(u32, Result<DetailsInvite, String>),
    Plugin(u32, Result<Contenu, String>),
    Equipement(u32, Etat),
    /// Temps de réponse en ms, ou `None` si le service ne répond pas.
    Latence(u32, Option<u32>),
    /// Le serveur ne répond pas (éteint ?).
    Injoignable,
    Erreur(String),
    Info(String),
}

pub fn lancer(
    connexion: Connexion,
    repeindre: impl Fn() + Send + Sync + 'static,
) -> (Sender<Commande>, Receiver<Evenement>) {
    let (tx_cmd, rx_cmd) = channel::<Commande>();
    let (tx_evt, rx_evt) = channel::<Evenement>();
    let repeindre = Arc::new(repeindre);

    thread::spawn(move || {
        let mut intervalle = connexion.rafraichissement;
        let mut client = construire(&connexion, &tx_evt);
        let mut config_widgets = connexion.widgets;
        let mut config_plugins = connexion.plugins;
        let mut sondes = connexion.sondes;
        let mut equipements = Surveillance::new(connexion.equipements);
        let mut prochaine_latence = Instant::now();
        let sondes_en_cours = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut suivis: Vec<(String, u32)> = Vec::new();
        let mut widgets = Widgets::new();
        let mut prochain = Instant::now();
        let mut prochain_widgets = Instant::now();
        let mut prochains_plugins: HashMap<u32, Instant> = HashMap::new();
        let en_cours: Arc<Mutex<HashSet<u32>>> = Arc::default();

        loop {
            // Réveil au plus tôt : Proxmox, un équipement ou un plugin.
            let mut echeance = equipements.echeance().map_or(prochain, |t| t.min(prochain));
            for p in &config_plugins {
                let t = *prochains_plugins.get(&p.id).unwrap_or(&Instant::now());
                echeance = echeance.min(t);
            }
            let mut rafraichir_proxmox = false;
            match rx_cmd.recv_timeout(echeance.saturating_duration_since(Instant::now())) {
                Ok(Commande::Rafraichir) => {
                    rafraichir_proxmox = true;
                    prochain_widgets = Instant::now();
                    prochains_plugins.clear();
                    equipements.tout_relire();
                }
                Err(RecvTimeoutError::Timeout) => rafraichir_proxmox = Instant::now() >= prochain,
                Ok(Commande::Reconfigurer(c)) => {
                    intervalle = c.rafraichissement;
                    client = construire(&c, &tx_evt);
                    config_widgets = c.widgets;
                    config_plugins = c.plugins;
                    sondes = c.sondes;
                    equipements.configurer(c.equipements);
                    prochaine_latence = Instant::now();
                    prochain_widgets = Instant::now();
                    prochains_plugins.clear();
                    rafraichir_proxmox = true;
                }
                Ok(Commande::Suivre(s)) => {
                    suivis = s;
                    rafraichir_proxmox = true;
                }
                Ok(Commande::RafraichirPlugin(id)) => {
                    prochains_plugins.remove(&id);
                }
                Ok(Commande::RafraichirEquipement(id)) => equipements.relire(id),
                Ok(Commande::AlimentationNoeud(commande)) => {
                    if let Some(cl) = &client {
                        let verbe = if commande == "reboot" {
                            "redémarrer"
                        } else {
                            "éteindre"
                        };
                        let evt = match cl.alimentation_noeud(&commande) {
                            Ok(()) => Evenement::Info(format!("Demande envoyée : {verbe} le nœud")),
                            Err(e) => {
                                Evenement::Erreur(format!("Impossible de {verbe} le nœud : {e}"))
                            }
                        };
                        let _ = tx_evt.send(evt);
                    }
                }
                Ok(Commande::Action {
                    genre,
                    vmid,
                    nom,
                    action,
                }) => {
                    if let Some(cl) = &client {
                        let evt = match cl.action(&genre, vmid, action) {
                            Ok(()) => Evenement::Info(format!(
                                "Demande envoyée : {} {nom} ({vmid})",
                                action.libelle()
                            )),
                            Err(e) => Evenement::Erreur(format!(
                                "Impossible de {} {nom} : {e}",
                                action.libelle()
                            )),
                        };
                        let _ = tx_evt.send(evt);
                    }
                    rafraichir_proxmox = true;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }

            // Plugins : chacun dans son propre thread, pour ne rien bloquer.
            for p in &config_plugins {
                let du = prochains_plugins
                    .get(&p.id)
                    .is_none_or(|t| Instant::now() >= *t);
                if !du {
                    continue;
                }
                if en_cours.lock().unwrap().contains(&p.id) {
                    // Encore en cours : on repasse dans une seconde.
                    prochains_plugins.insert(p.id, Instant::now() + Duration::from_secs(1));
                    continue;
                }
                prochains_plugins.insert(p.id, Instant::now() + p.intervalle);
                en_cours.lock().unwrap().insert(p.id);
                let (p, tx, en_cours, repeindre) = (
                    p.clone(),
                    tx_evt.clone(),
                    en_cours.clone(),
                    repeindre.clone(),
                );
                thread::spawn(move || {
                    let r = plugins::executer(&p.source);
                    en_cours.lock().unwrap().remove(&p.id);
                    let _ = tx.send(Evenement::Plugin(p.id, r));
                    repeindre();
                });
            }

            equipements.lancer_dus(&tx_evt, &repeindre);

            if rafraichir_proxmox {
                if let Some(cl) = &client {
                    match cl.ressources() {
                        Ok(r) => {
                            let _ = tx_evt.send(Evenement::Ressources(r));
                            if let Ok(n) = cl.noeud() {
                                let _ = tx_evt.send(Evenement::Noeud(n));
                            }
                            for (genre, vmid) in &suivis {
                                let _ = tx_evt
                                    .send(Evenement::Details(*vmid, cl.details(genre, *vmid)));
                            }
                        }
                        Err(e) if e == INJOIGNABLE => {
                            let _ = tx_evt.send(Evenement::Injoignable);
                        }
                        Err(e) => {
                            let _ = tx_evt.send(Evenement::Erreur(e));
                        }
                    }
                }
                repeindre();
                prochain = Instant::now() + intervalle;
            }

            // Temps de réponse des services, dans un thread à part.
            if !sondes.is_empty()
                && Instant::now() >= prochaine_latence
                && !sondes_en_cours.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                prochaine_latence = Instant::now() + INTERVALLE_LATENCE;
                let (liste, tx, drapeau, repeindre) = (
                    sondes.clone(),
                    tx_evt.clone(),
                    sondes_en_cours.clone(),
                    repeindre.clone(),
                );
                thread::spawn(move || {
                    for (vmid, url) in liste {
                        let _ = tx.send(Evenement::Latence(vmid, mesurer(&url)));
                    }
                    drapeau.store(false, std::sync::atomic::Ordering::SeqCst);
                    repeindre();
                });
            }

            if Instant::now() >= prochain_widgets {
                for w in &config_widgets {
                    let _ = tx_evt.send(Evenement::Widget(w.vmid, widgets.lire(w)));
                    repeindre();
                }
                prochain_widgets = Instant::now() + INTERVALLE_WIDGETS;
            }
        }
    });

    (tx_cmd, rx_evt)
}

fn construire(c: &Connexion, tx: &Sender<Evenement>) -> Option<Client> {
    if c.secret.is_empty() {
        let _ = tx.send(Evenement::Erreur(
            "Aucun secret de jeton : ouvre ⚙ Réglages pour l'enregistrer".into(),
        ));
        return None;
    }
    match Client::new(&c.url, &c.noeud, &c.jeton_id, &c.secret, &c.certificat_ca) {
        Ok(cl) => Some(cl),
        Err(e) => {
            let _ = tx.send(Evenement::Erreur(e));
            None
        }
    }
}

/// Temps de réponse HTTP d'une URL, en millisecondes. Les certificats
/// auto-signés sont acceptés : on ne fait que vérifier que le service répond.
fn mesurer(url: &str) -> Option<u32> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(3))
        .danger_accept_invalid_certs(true)
        .build()
        .ok()?;
    let debut = Instant::now();
    client.get(url).send().ok()?;
    Some(debut.elapsed().as_millis() as u32)
}
