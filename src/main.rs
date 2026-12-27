//! Proxboard : tableau de bord natif et léger pour Proxmox VE.

// Pas de fenêtre de console en version release sous Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions;
mod api;
mod config;
mod equipements;
mod icones;
#[cfg(windows)]
mod instance;
mod paquets;
mod plugins;
mod secret;
mod theme;
mod widgets;
mod wol;
mod worker;

use api::{Action, DetailsInvite, InfoNoeud, Ressource};
use config::{Config, Equipement, Lien, Machine, Plugin, Serveur, TYPES_WIDGET, Widget};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, TextureHandle, pos2, vec2,
};
use icones::Icones;
use paquets::Paquet;
use plugins::Contenu;
#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use theme::*;
use widgets::{ConfigWidget, Stats, taille};
use worker::{Commande, Connexion, Evenement, ExecPlugin};

const LARGEUR_MAX: f32 = 1500.0;
const H_ENTETE_TUILE: f32 = 58.0;
const H_RANGEE_STATS: f32 = 44.0;
const H_BLOC: f32 = 76.0;
const H_DEPLIE_GRAPHES: f32 = 104.0;
const H_DEPLIE_ACTIONS: f32 = 40.0;

fn main() -> eframe::Result {
    #[cfg(windows)]
    let Some(instance) = instance::Instance::ouvrir() else {
        return Ok(());
    };
    let config = Config::charger();
    let (titre, logo) = match &config {
        Ok(c) => (c.serveur.titre.clone(), c.serveur.logo.clone()),
        Err(_) => ("Proxboard".into(), String::new()),
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(if titre.is_empty() {
            "Proxboard"
        } else {
            &titre
        })
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([520.0, 400.0]);
    if let Some(icone) = icone_fenetre(&logo) {
        viewport = viewport.with_icon(icone);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Proxboard",
        options,
        Box::new(move |cc| {
            #[cfg(windows)]
            if let Ok(RawWindowHandle::Win32(f)) = cc.window_handle().map(|h| h.as_raw()) {
                instance.surveiller(f.hwnd.get());
            }
            Ok(Box::new(App::new(cc, config)))
        }),
    )
}

/// Logo de Proxboard, intégré à l'exécutable.
const LOGO: &[u8] = include_bytes!("../assets/proxboard-256.png");

/// Icône de la fenêtre et de la barre des tâches : le logo choisi dans les
/// Réglages s'il s'agit d'un fichier local, sinon celui de Proxboard.
fn icone_fenetre(logo: &str) -> Option<egui::IconData> {
    let img = image::open(logo.trim())
        .or_else(|_| image::load_from_memory(LOGO))
        .ok()?
        .to_rgba8();
    Some(egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}

/// Ce que la fenêtre de confirmation déclenche si on accepte.
enum Cible {
    Invite {
        genre: String,
        vmid: u32,
        nom: String,
        action: Action,
    },
    Noeud(String),
    Import(Box<Config>),
}

struct Confirmation {
    titre: String,
    /// Lignes d'explication (texte, couleur).
    lignes: Vec<(String, Color32)>,
    cible: Cible,
    /// Bloqué : seul « Compris » est proposé.
    bloque: bool,
    libelle_ok: String,
}

/// Identifiant d'une tuile, pour le glisser-déposer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cle {
    Machine(u32),
    Plugin(u32),
    Equipement(u32),
}

/// Fenêtre « Modifier » : la machine et le secret du widget en cours de saisie.
struct Edition {
    machine: Machine,
    secret_widget: String,
}

/// Ce qu'un clic dans une tuile ou son menu demande de faire.
#[derive(Clone)]
enum Demande {
    Alimentation(Action),
    Lien(String),
    Ssh,
    Console,
    Modifier,
    BasculerMasque,
}

/// Ce que la touche Entrée ouvre dans la recherche.
#[derive(Clone)]
enum PremierResultat {
    Machine(Ressource, Demande),
    Equipement(Equipement),
}

/// Fenêtre d'édition d'un équipement externe.
struct EditionEquipement {
    equipement: Equipement,
    /// Deuxième clic sur « Supprimer ».
    confirmer: bool,
}

struct Fond {
    /// Image d'origine réduite (pour flouter vite), et son chemin.
    source: Option<(String, image::RgbaImage)>,
    /// Texture affichée, et la clé (chemin, flou) qui l'a produite.
    texture: Option<TextureHandle>,
    cle: (String, u32),
    /// Clé demandée pendant qu'on bouge le curseur : recalcul après une courte pause.
    attente: Option<((String, u32), Instant)>,
}

struct App {
    cfg: Config,
    tx: Sender<Commande>,
    rx: Receiver<Evenement>,
    ressources: Vec<Ressource>,
    noeud: Option<InfoNoeud>,
    stats: HashMap<u32, Result<Stats, String>>,
    derniere_maj: Option<Instant>,
    erreur: Option<String>,
    messages: Vec<(String, Instant)>,
    mode_edition: bool,
    reglages: Option<(Serveur, String)>,
    edition: Option<Edition>,
    confirmation: Option<Confirmation>,
    icones: Icones,
    fond: Fond,
    opacite_appliquee: u8,
    /// Logo de Proxboard (affiché quand aucun logo n'est réglé).
    logo_defaut: Option<TextureHandle>,
    /// Machines dépliées (chevron) et leurs détails.
    deplies: HashSet<u32>,
    details: HashMap<u32, Result<DetailsInvite, String>>,
    suivis_envoyes: Vec<(String, u32)>,
    /// Dernier contenu reçu de chaque plugin.
    contenus: HashMap<u32, Result<Contenu, String>>,
    edition_plugin: Option<EditionPlugin>,
    /// Paquets trouvés dans le dossier des plugins, et fenêtre du catalogue.
    paquets: Vec<Paquet>,
    catalogue: bool,
    /// Le serveur ne répond pas : écran « Serveur éteint ».
    injoignable: bool,
    /// Heure d'envoi du paquet Wake-on-LAN.
    reveil: Option<Instant>,
    latences: HashMap<u32, Option<u32>>,
    recherche: String,
    /// Action du premier résultat (Entrée dans la recherche).
    premier_resultat: Option<PremierResultat>,
    /// Dernier état reçu de chaque équipement externe.
    etats_equipements: HashMap<u32, equipements::Etat>,
    edition_equipement: Option<EditionEquipement>,
    /// Glisser-déposer (mode édition) : tuile tenue, et zones des tuiles de cette image.
    glisse: Option<Cle>,
    zones: Vec<(Cle, Rect, String)>,
}

/// Fenêtre d'édition d'une tuile plugin.
struct EditionPlugin {
    plugin: Plugin,
    /// Deuxième clic sur « Supprimer ».
    confirmer: bool,
    /// Secrets saisis (paramètre → valeur), enregistrés à la validation.
    secrets: HashMap<String, String>,
}

impl EditionPlugin {
    fn new(plugin: Plugin) -> Self {
        Self {
            plugin,
            confirmer: false,
            secrets: HashMap::new(),
        }
    }
}

/// Une tuile de la grille : une machine Proxmox, un plugin ou un équipement externe.
#[derive(Clone)]
enum Item {
    Machine(Ressource),
    Plugin(Plugin),
    Equipement(Equipement),
}

fn connexion(cfg: &Config) -> Connexion {
    let s = &cfg.serveur;
    Connexion {
        url: s.url.clone(),
        noeud: s.noeud.clone(),
        jeton_id: s.jeton_id.clone(),
        secret: secret::lire(&s.jeton_id).unwrap_or_default(),
        certificat_ca: s.certificat_ca.clone(),
        rafraichissement: Duration::from_secs(s.rafraichissement_s.max(2)),
        widgets: cfg
            .machines
            .iter()
            .filter_map(|m| {
                let w = m.widget.as_ref().filter(|w| !w.genre.is_empty())?;
                Some(ConfigWidget {
                    vmid: m.vmid,
                    genre: w.genre.clone(),
                    url: w.url.clone(),
                    secret: secret::lire_widget(m.vmid).unwrap_or_default(),
                })
            })
            .collect(),
        sondes: if s.latence_services {
            cfg.machines
                .iter()
                .filter_map(|m| {
                    m.liens
                        .first()
                        .filter(|l| !l.url.trim().is_empty())
                        .map(|l| (m.vmid, l.url.clone()))
                })
                .collect()
        } else {
            Vec::new()
        },
        equipements: cfg.equipements.clone(),
        plugins: {
            let paquets = paquets::scanner(&paquets::dossier(&s.dossier_plugins));
            cfg.plugins
                .iter()
                .map(|p| ExecPlugin {
                    id: p.id,
                    source: paquets::source(p, &paquets),
                    intervalle: Duration::from_secs(p.intervalle_s.max(5)),
                })
                .collect()
        },
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, config: Result<Config, String>) -> Self {
        let (cfg, erreur) = match config {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(e)),
        };
        appliquer_style(&cc.egui_ctx, cfg.serveur.opacite_menus);
        let cfg_dossier_plugins = cfg.serveur.dossier_plugins.clone();
        let ctx = cc.egui_ctx.clone();
        let (tx, rx) = worker::lancer(connexion(&cfg), move || ctx.request_repaint());
        Self {
            cfg,
            tx,
            rx,
            ressources: Vec::new(),
            noeud: None,
            stats: HashMap::new(),
            derniere_maj: None,
            erreur,
            messages: Vec::new(),
            mode_edition: false,
            reglages: None,
            edition: None,
            confirmation: None,
            icones: Icones::new(),
            fond: Fond {
                source: None,
                texture: None,
                cle: (String::new(), 0),
                attente: None,
            },
            opacite_appliquee: u8::MAX - 1,
            logo_defaut: icones::decoder(LOGO).map(|img| {
                cc.egui_ctx
                    .load_texture("logo_proxboard", img, egui::TextureOptions::LINEAR)
            }),
            deplies: HashSet::new(),
            details: HashMap::new(),
            suivis_envoyes: Vec::new(),
            contenus: HashMap::new(),
            edition_plugin: None,
            paquets: paquets::scanner(&paquets::dossier(&cfg_dossier_plugins)),
            catalogue: false,
            injoignable: false,
            reveil: None,
            latences: HashMap::new(),
            recherche: String::new(),
            premier_resultat: None,
            etats_equipements: HashMap::new(),
            edition_equipement: None,
            glisse: None,
            zones: Vec::new(),
        }
    }

    fn message(&mut self, texte: impl Into<String>) {
        self.messages.push((texte.into(), Instant::now()));
    }

    fn resultat(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.erreur = Some(e);
        }
    }

    fn enregistrer_config(&mut self) {
        let r = self.cfg.enregistrer();
        self.resultat(r);
    }

    fn reconfigurer(&mut self) {
        let _ = self.tx.send(Commande::Reconfigurer(connexion(&self.cfg)));
    }

    fn machine(&self, vmid: u32) -> Machine {
        self.cfg.machine(vmid).cloned().unwrap_or_default()
    }

    fn nom_affiche(&self, r: &Ressource) -> String {
        let m = self.machine(r.vmid.unwrap_or(0));
        if !m.nom.is_empty() {
            m.nom
        } else {
            r.name
                .clone()
                .unwrap_or_else(|| r.vmid.unwrap_or(0).to_string())
        }
    }

    fn groupe(&self, r: &Ressource) -> String {
        let m = self.machine(r.vmid.unwrap_or(0));
        if !m.groupe.is_empty() {
            m.groupe
        } else if r.genre == "lxc" {
            "Conteneurs".into()
        } else {
            "Machines virtuelles".into()
        }
    }

    // ================= Événements et actions =================

    fn lire_evenements(&mut self) {
        while let Ok(evt) = self.rx.try_recv() {
            match evt {
                Evenement::Ressources(r) => {
                    if self.injoignable && self.reveil.is_some() {
                        self.message("Le serveur est de nouveau joignable");
                    }
                    self.injoignable = false;
                    self.reveil = None;
                    self.ressources = r;
                    self.derniere_maj = Some(Instant::now());
                    self.erreur = None;
                }
                Evenement::Noeud(n) => self.noeud = Some(n),
                Evenement::Widget(vmid, s) => {
                    self.stats.insert(vmid, s);
                }
                Evenement::Details(vmid, d) => {
                    self.details.insert(vmid, d);
                }
                Evenement::Plugin(id, c) => {
                    self.contenus.insert(id, c);
                }
                Evenement::Equipement(id, etat) => {
                    self.etats_equipements.insert(id, etat);
                }
                Evenement::Injoignable => self.injoignable = true,
                Evenement::Latence(vmid, l) => {
                    self.latences.insert(vmid, l);
                }
                Evenement::Erreur(e) => self.erreur = Some(e),
                Evenement::Info(m) => self.message(m),
            }
        }
        self.messages
            .retain(|(_, t)| t.elapsed() < Duration::from_secs(6));
    }

    fn executer(&mut self, r: &Ressource, demande: Demande) {
        let vmid = r.vmid.unwrap_or(0);
        let m = self.machine(vmid);
        match demande {
            Demande::Alimentation(action) => {
                let nom = self.nom_affiche(r);
                let cible = Cible::Invite {
                    genre: r.genre.clone(),
                    vmid,
                    nom: nom.clone(),
                    action,
                };
                if action == Action::Demarrer {
                    if let Some(c) = self.garde_fou_memoire(r, &nom, cible) {
                        self.confirmation = Some(c);
                    }
                } else if m.critique {
                    self.confirmation = Some(Confirmation {
                        titre: "Confirmation".into(),
                        lignes: vec![
                            (
                                format!(
                                    "Voulez-vous vraiment {} {nom} ({vmid}) ?",
                                    action.libelle()
                                ),
                                TEXTE,
                            ),
                            (
                                "Machine critique : réseau ou Active Directory du lab.".into(),
                                ORANGE,
                            ),
                        ],
                        cible,
                        bloque: false,
                        libelle_ok: "Oui".into(),
                    });
                } else {
                    self.envoyer(cible);
                }
            }
            Demande::Lien(url) => {
                let res = actions::ouvrir_lien(&url);
                self.resultat(res);
            }
            Demande::Ssh => {
                if m.hote.is_empty() {
                    self.message(format!(
                        "Aucun hôte SSH pour {} : clic droit → Modifier",
                        self.nom_affiche(r)
                    ));
                } else {
                    let utilisateur = if m.ssh_utilisateur.is_empty() {
                        self.cfg.serveur.ssh_utilisateur_defaut.clone()
                    } else {
                        m.ssh_utilisateur.clone()
                    };
                    let res = actions::ouvrir_ssh(&utilisateur, &m.hote, m.ssh_port);
                    self.resultat(res);
                }
            }
            Demande::Console => {
                let s = &self.cfg.serveur;
                let res = actions::ouvrir_console(
                    &s.url,
                    &s.noeud,
                    &r.genre,
                    vmid,
                    r.name.as_deref().unwrap_or(""),
                );
                self.resultat(res);
            }
            Demande::Modifier => {
                let mut m = m;
                m.vmid = vmid;
                if m.icone.is_empty() {
                    m.icone = icones::deviner(r.name.as_deref().unwrap_or(""), &r.genre);
                }
                self.edition = Some(Edition {
                    machine: m,
                    secret_widget: String::new(),
                });
            }
            Demande::BasculerMasque => {
                let m = self.cfg.machine_mut(vmid);
                m.masque = !m.masque;
                self.enregistrer_config();
            }
        }
    }

    fn accent(&self) -> Color32 {
        let [r, v, b] = self.apparence().couleur_accent;
        Color32::from_rgb(r, v, b)
    }

    /// Prévient le thread de fond des machines dépliées à suivre.
    fn mettre_a_jour_suivis(&mut self) {
        let mut suivis: Vec<(String, u32)> = self
            .ressources
            .iter()
            .filter(|r| r.est_invite() && self.deplies.contains(&r.vmid.unwrap_or(0)))
            .map(|r| (r.genre.clone(), r.vmid.unwrap_or(0)))
            .collect();
        suivis.sort();
        if suivis != self.suivis_envoyes {
            self.suivis_envoyes = suivis.clone();
            let _ = self.tx.send(Commande::Suivre(suivis));
        }
    }

    /// Vérifie la mémoire avant un démarrage. Envoie directement si tout va
    /// bien, sinon renvoie la fenêtre d'avertissement (ou de blocage).
    fn garde_fou_memoire(
        &mut self,
        r: &Ressource,
        nom: &str,
        cible: Cible,
    ) -> Option<Confirmation> {
        let s = &self.cfg.serveur;
        let noeud = self
            .ressources
            .iter()
            .find(|n| n.genre == "node" && n.node.as_deref() == Some(&s.noeud));
        let (Some(n), true) = (noeud, s.garde_memoire) else {
            self.envoyer(cible);
            return None;
        };
        let (utilisee, totale) = (n.mem.unwrap_or(0) as f64, n.maxmem.unwrap_or(0) as f64);
        let besoin = r.maxmem.unwrap_or(0) as f64;
        if totale <= 0.0 || utilisee + besoin <= totale {
            self.envoyer(cible);
            return None;
        }
        let bloque = s.garde_bloquer;
        let mut lignes = vec![
            (
                format!("Démarrer {nom} dépasserait la mémoire du serveur :"),
                TEXTE,
            ),
            (
                format!("  utilisée aujourd'hui : {}", taille(utilisee)),
                TEXTE_DOUX,
            ),
            (
                format!("  + allouée à {nom} : {}", taille(besoin)),
                TEXTE_DOUX,
            ),
            (
                format!(
                    "  = {} pour {} de RAM physique",
                    taille(utilisee + besoin),
                    taille(totale)
                ),
                ORANGE,
            ),
        ];
        lignes.push(if bloque {
            ("Démarrage bloqué (⚙ Réglages → Garde-fou mémoire). Arrête d'abord une autre machine.".into(), ORANGE)
        } else {
            ("Le serveur risque de ralentir ou d'arrêter des machines.".into(), TEXTE_DOUX)
        });
        Some(Confirmation {
            titre: "Mémoire insuffisante".into(),
            lignes,
            cible,
            bloque,
            libelle_ok: "Démarrer quand même".into(),
        })
    }

    fn envoyer(&mut self, cible: Cible) {
        match cible {
            Cible::Invite {
                genre,
                vmid,
                nom,
                action,
            } => {
                let _ = self.tx.send(Commande::Action {
                    genre,
                    vmid,
                    nom,
                    action,
                });
            }
            Cible::Noeud(commande) => {
                let _ = self.tx.send(Commande::AlimentationNoeud(commande));
            }
            Cible::Import(nouvelle) => {
                let r = self.cfg.sauvegarder_copie();
                self.resultat(r);
                self.cfg = *nouvelle;
                self.enregistrer_config();
                self.reconfigurer();
                self.reglages = None;
                self.fond.source = None;
                self.message("Configuration importée (l'ancienne est dans config.toml.bak)");
            }
        }
    }

    fn reveiller(&mut self) {
        let s = &self.cfg.serveur;
        match wol::reveiller(&s.mac_wol, &s.broadcast_wol) {
            Ok(()) => {
                self.reveil = Some(Instant::now());
                self.message("Paquet Wake-on-LAN envoyé");
            }
            Err(e) => self.erreur = Some(format!("Réveil impossible : {e}")),
        }
    }

    /// Écran affiché quand le serveur ne répond pas.
    fn ecran_eteint(&mut self, ui: &mut egui::Ui) {
        ui.add_space(60.0);
        let largeur = 480.0_f32.min(ui.available_width());
        let x = ui.max_rect().center().x - largeur / 2.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 250.0), Sense::hover());
        let carte = Rect::from_min_size(pos2(x, rect.top()), vec2(largeur, 250.0));
        let painter = ui.painter();
        panneau(painter, carte, fond_tuile(false));
        painter.text(
            carte.center_top() + vec2(0.0, 44.0),
            Align2::CENTER_CENTER,
            "⏻",
            FontId::proportional(38.0),
            TEXTE_FAIBLE,
        );
        painter.text(
            carte.center_top() + vec2(0.0, 92.0),
            Align2::CENTER_CENTER,
            "Serveur éteint ou injoignable",
            FontId::proportional(18.0),
            TEXTE,
        );
        painter.text(
            carte.center_top() + vec2(0.0, 116.0),
            Align2::CENTER_CENTER,
            &self.cfg.serveur.url,
            FontId::proportional(12.0),
            TEXTE_FAIBLE,
        );

        let zone_bas = Rect::from_min_size(
            pos2(carte.left() + 30.0, carte.top() + 140.0),
            vec2(largeur - 60.0, 100.0),
        );
        let mut reveiller = false;
        let mut reessayer = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(zone_bas), |ui| {
            ui.vertical_centered(|ui| {
                match self.reveil {
                    Some(t) => {
                        let s = t.elapsed().as_secs();
                        let accent = self.accent();
                        ui.label(RichText::new(format!("Réveil en cours… {s} s")).color(TEXTE));
                        ui.add(egui::ProgressBar::new((s as f32 / 120.0).min(1.0)).fill(accent).desired_width(largeur - 80.0));
                        let aide = if s < 180 {
                            "Le serveur répond en général en 1 à 2 minutes."
                        } else {
                            "Toujours rien : vérifie que le Wake-on-LAN est activé dans le BIOS et sur la carte réseau."
                        };
                        ui.label(RichText::new(aide).size(11.5).color(TEXTE_FAIBLE));
                        if s >= 180 && ui.button("Renvoyer le paquet").clicked() {
                            reveiller = true;
                        }
                    }
                    None if self.cfg.serveur.mac_wol.trim().is_empty() => {
                        ui.label(RichText::new("Pour le réveiller d'ici, indique son adresse MAC dans ⚙ Réglages → Serveur.").color(TEXTE_DOUX));
                        if ui.button("Réessayer la connexion").clicked() {
                            reessayer = true;
                        }
                    }
                    None => {
                        let b = egui::Button::new(RichText::new("⚡  Réveiller le serveur").size(15.0).color(Color32::WHITE))
                            .fill(self.accent())
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(220.0, 38.0));
                        if ui.add(b).clicked() {
                            reveiller = true;
                        }
                        ui.add_space(4.0);
                        if ui.button("Réessayer la connexion").clicked() {
                            reessayer = true;
                        }
                    }
                }
            });
        });
        ui.advance_cursor_after_rect(rect);
        if reveiller {
            self.reveiller();
        }
        if reessayer {
            let _ = self.tx.send(Commande::Rafraichir);
        }
        if self.reveil.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }

    /// Range la tuile `source` juste avant `cible` (et dans son groupe).
    fn deplacer(&mut self, source: Cle, cible: Cle, groupe: String) {
        if source == cible {
            return;
        }
        let mut liste: Vec<(i32, u32, Cle)> = Vec::new();
        for r in self.ressources.iter().filter(|r| r.est_invite()) {
            let v = r.vmid.unwrap_or(0);
            if self.groupe(r) == groupe || Cle::Machine(v) == source {
                liste.push((self.machine(v).ordre, v, Cle::Machine(v)));
            }
        }
        for p in &self.cfg.plugins {
            let g = if p.groupe.is_empty() {
                "Plugins"
            } else {
                &p.groupe
            };
            if g == groupe || Cle::Plugin(p.id) == source {
                liste.push((p.ordre, p.id, Cle::Plugin(p.id)));
            }
        }
        for e in &self.cfg.equipements {
            if e.groupe() == groupe || Cle::Equipement(e.id) == source {
                liste.push((e.ordre, e.id, Cle::Equipement(e.id)));
            }
        }
        liste.sort_by_key(|(o, id, _)| (*o, *id));
        // On renumérote à partir du plus petit ordre du groupe, pour que le
        // groupe garde sa place par rapport aux autres.
        let base = liste
            .iter()
            .filter(|(_, _, c)| *c != source)
            .map(|(o, _, _)| *o)
            .min()
            .unwrap_or(0);
        let mut cles: Vec<Cle> = liste
            .into_iter()
            .map(|(_, _, c)| c)
            .filter(|c| *c != source)
            .collect();
        let pos = cles.iter().position(|c| *c == cible).unwrap_or(cles.len());
        cles.insert(pos, source);
        for (i, c) in cles.iter().enumerate() {
            let ordre = base + i as i32;
            match c {
                Cle::Machine(v) => {
                    let m = self.cfg.machine_mut(*v);
                    m.ordre = ordre;
                    if *c == source {
                        m.groupe = groupe.clone();
                    }
                }
                Cle::Plugin(id) => {
                    if let Some(p) = self.cfg.plugins.iter_mut().find(|p| p.id == *id) {
                        p.ordre = ordre;
                        if *c == source {
                            p.groupe = groupe.clone();
                        }
                    }
                }
                Cle::Equipement(id) => {
                    if let Some(e) = self.cfg.equipements.iter_mut().find(|e| e.id == *id) {
                        e.ordre = ordre;
                        if *c == source {
                            e.groupe = groupe.clone();
                        }
                    }
                }
            }
        }
        self.enregistrer_config();
    }

    /// Gère le dépôt d'une tuile glissée (appelé une fois par image).
    fn fin_glisser(&mut self, ctx: &egui::Context) {
        let Some(source) = self.glisse else { return };
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if ctx.input(|i| i.pointer.any_released()) {
            self.glisse = None;
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
                && let Some((cible, _, groupe)) =
                    self.zones.iter().find(|(_, r, _)| r.contains(pos)).cloned()
            {
                self.deplacer(source, cible, groupe);
            }
        }
    }

    /// Dessine le retour visuel du glisser-déposer sur une tuile.
    fn marquer_glisser(&self, painter: &egui::Painter, rect: Rect, cle: Cle, ctx: &egui::Context) {
        let Some(source) = self.glisse else { return };
        if source == cle {
            painter.rect_filled(
                rect,
                CornerRadius::same(ARRONDI),
                Color32::from_black_alpha(120),
            );
        } else if ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| rect.contains(p))
        {
            painter.rect_stroke(
                rect,
                CornerRadius::same(ARRONDI),
                egui::Stroke::new(2.0, self.accent()),
                egui::StrokeKind::Inside,
            );
        }
    }

    /// Vrai si la recherche en cours correspond à ce texte.
    fn correspond(&self, champs: &[&str]) -> bool {
        let q = self.recherche.trim().to_lowercase();
        q.is_empty() || champs.iter().any(|c| c.to_lowercase().contains(&q))
    }

    // ================= Fond =================

    /// Réglages d'apparence en vigueur : ceux de la fenêtre Réglages ouverte
    /// (aperçu en direct), sinon ceux enregistrés.
    fn apparence(&self) -> &Serveur {
        self.reglages
            .as_ref()
            .map(|(s, _)| s)
            .unwrap_or(&self.cfg.serveur)
    }

    fn dessiner_fond(&mut self, ui: &egui::Ui) {
        let rect = ui.max_rect();
        let s = self.apparence();
        let chemin = s.fond_image.trim().to_string();
        let flou = (s.fond_flou.max(0.0) * 10.0).round() as u32;
        let sombre = s.fond_assombrissement;

        if chemin.is_empty() {
            self.fond.texture = None;
            self.fond.cle = (String::new(), 0);
            degrade(ui.painter(), rect);
            return;
        }

        // 1. Charger et réduire l'image quand le chemin change.
        if self.fond.source.as_ref().map(|(c, _)| c) != Some(&chemin) {
            match image::open(&chemin) {
                Ok(img) => {
                    let img = if img.width() > 1600 || img.height() > 1600 {
                        img.resize(1600, 1600, image::imageops::FilterType::Triangle)
                    } else {
                        img
                    };
                    self.fond.source = Some((chemin.clone(), img.to_rgba8()));
                    self.fond.attente = None;
                    self.fond.cle = (String::new(), 0); // force le recalcul
                }
                Err(e) => {
                    self.fond.source = Some((chemin.clone(), image::RgbaImage::new(1, 1)));
                    self.erreur = Some(format!("Image de fond illisible : {e}"));
                }
            }
        }

        // 2. Recalculer la texture floutée, sans le faire à chaque image pendant
        //    qu'on bouge le curseur (pause de 250 ms).
        let cle = (chemin, flou);
        if cle != self.fond.cle {
            let pret = self.fond.texture.is_none()
                || self.fond.cle.0 != cle.0
                || matches!(&self.fond.attente, Some((k, t)) if *k == cle && t.elapsed() > Duration::from_millis(250));
            if pret {
                if let Some((_, src)) = &self.fond.source {
                    let img = if flou > 0 {
                        image::imageops::fast_blur(src, flou as f32 / 10.0)
                    } else {
                        src.clone()
                    };
                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    );
                    self.fond.texture = Some(ui.ctx().load_texture(
                        "fond",
                        ci,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                self.fond.cle = cle;
                self.fond.attente = None;
            } else if self.fond.attente.as_ref().map(|(k, _)| k) != Some(&cle) {
                self.fond.attente = Some((cle, Instant::now()));
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
        }

        let painter = ui.painter();
        match &self.fond.texture {
            Some(t) => {
                painter.image(
                    t.id(),
                    rect,
                    uv_couvrant(t.resolution_vec2(), rect),
                    Color32::WHITE,
                );
                painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(sombre));
            }
            None => degrade(painter, rect),
        }
    }

    // ================= En-tête =================

    fn entete(&mut self, ui: &mut egui::Ui) {
        let (titre, logo) = {
            let s = self.apparence();
            (s.titre.clone(), s.logo.trim().to_string())
        };
        let texture_logo = if logo.is_empty() {
            self.logo_defaut.clone()
        } else {
            self.icones
                .obtenir(ui.ctx(), &logo)
                .or_else(|| self.logo_defaut.clone())
        };
        ui.horizontal(|ui| {
            match texture_logo {
                Some(t) => {
                    let h = 34.0;
                    let ratio = t.resolution_vec2().x / t.resolution_vec2().y.max(1.0);
                    ui.add(egui::Image::new(&t).fit_to_exact_size(vec2(h * ratio, h)));
                }
                None => {
                    ui.label(RichText::new("🏠").size(24.0));
                }
            }
            if !titre.is_empty() {
                ui.label(RichText::new(titre).size(22.0).color(TEXTE));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if bouton_discret(ui, "⚙", "Réglages").clicked() {
                    self.reglages = Some((self.cfg.serveur.clone(), String::new()));
                }
                let plus = bouton_discret(ui, "＋", "Ajouter un équipement ou un plugin");
                egui::Popup::menu(&plus).show(|ui| {
                    if ui.button("🖥  Équipement externe…").clicked() {
                        self.edition_equipement = Some(EditionEquipement {
                            equipement: Equipement::default(),
                            confirmer: false,
                        });
                    }
                    if ui.button("🔌  Plugin…").clicked() {
                        self.paquets =
                            paquets::scanner(&paquets::dossier(&self.cfg.serveur.dossier_plugins));
                        self.catalogue = true;
                    }
                });
                let titre = if self.mode_edition {
                    "✏ Terminer"
                } else {
                    "✏"
                };
                if bouton_discret(
                    ui,
                    titre,
                    "Mode édition : affiche les machines masquées, clic = Modifier",
                )
                .clicked()
                {
                    self.mode_edition = !self.mode_edition;
                }
                if bouton_discret(ui, "⟳", "Rafraîchir (Ctrl+R)").clicked() {
                    let _ = self.tx.send(Commande::Rafraichir);
                }
                ui.add_space(6.0);
                let champ = egui::TextEdit::singleline(&mut self.recherche)
                    .hint_text("🔍  Rechercher…  (Ctrl+F)")
                    .desired_width(230.0)
                    .margin(egui::Margin::symmetric(10, 7));
                let rep = ui.add(champ);
                let (ctrl_f, ctrl_r, echap, entree) = ui.input(|i| {
                    (
                        i.modifiers.command && i.key_pressed(egui::Key::F),
                        i.modifiers.command && i.key_pressed(egui::Key::R),
                        i.key_pressed(egui::Key::Escape),
                        i.key_pressed(egui::Key::Enter),
                    )
                });
                if ctrl_f {
                    rep.request_focus();
                }
                if ctrl_r {
                    let _ = self.tx.send(Commande::Rafraichir);
                }
                if (rep.has_focus() || rep.lost_focus()) && echap {
                    self.recherche.clear();
                    rep.surrender_focus();
                }
                if rep.lost_focus()
                    && entree
                    && let Some(premier) = self.premier_resultat.clone()
                {
                    match premier {
                        PremierResultat::Machine(r, d) => self.executer(&r, d),
                        PremierResultat::Equipement(e) => self.ouvrir_equipement(&e),
                    }
                }
            });
        });
    }

    // ================= Bandeau : nœud, stockages, réseau =================

    fn bandeau(&mut self, ui: &mut egui::Ui) {
        let noeud_nom = self.cfg.serveur.noeud.clone();
        let noeud = self
            .ressources
            .iter()
            .find(|r| r.genre == "node" && r.node.as_deref() == Some(&noeud_nom))
            .cloned();
        let info = self.noeud.clone().unwrap_or_default();
        let accent = self.accent();

        struct Bloc {
            titre: String,
            lignes: Vec<String>,
            /// (fraction, texte au centre, légende sous le cercle)
            cercles: Vec<(f32, String, String)>,
        }
        let pct = |f: f32| format!("{:.0}%", f * 100.0);
        let mut blocs: Vec<Bloc> = Vec::new();
        match &noeud {
            Some(n) if n.status.as_deref() == Some("online") => {
                let cpu = n.cpu.unwrap_or(0.0) as f32;
                let mem = n.mem.unwrap_or(0) as f32 / n.maxmem.unwrap_or(1).max(1) as f32;
                blocs.push(Bloc {
                    titre: noeud_nom.to_uppercase(),
                    lignes: vec![
                        info.modele_cpu.replace("(R)", "").replace("(TM)", ""),
                        format!(
                            "{} / {}  ·  allumé depuis {}",
                            taille(n.mem.unwrap_or(0) as f64),
                            taille(n.maxmem.unwrap_or(0) as f64),
                            duree(n.uptime.unwrap_or(0))
                        ),
                        format!(
                            "Alloué aux machines allumées : {}",
                            taille(
                                self.ressources
                                    .iter()
                                    .filter(|x| x.est_invite() && x.en_marche())
                                    .map(|x| x.maxmem.unwrap_or(0) as f64)
                                    .sum()
                            )
                        ),
                    ],
                    cercles: vec![(cpu, pct(cpu), "CPU".into()), (mem, pct(mem), "RAM".into())],
                });
            }
            _ => blocs.push(Bloc {
                titre: noeud_nom.to_uppercase(),
                lignes: vec!["Hors ligne".into()],
                cercles: vec![],
            }),
        }
        let mut stockages: Vec<&Ressource> = self
            .ressources
            .iter()
            .filter(|r| r.genre == "storage" && r.status.as_deref() == Some("available"))
            .collect();
        stockages.sort_by(|a, b| a.storage.cmp(&b.storage));
        for st in stockages {
            let (u, t) = (st.disk.unwrap_or(0) as f64, st.maxdisk.unwrap_or(0) as f64);
            let f = if t > 0.0 { (u / t) as f32 } else { 0.0 };
            blocs.push(Bloc {
                titre: st.storage.clone().unwrap_or_default(),
                lignes: vec![
                    format!("{} libres", taille(t - u)),
                    format!("{} / {}", taille(u), taille(t)),
                ],
                cercles: vec![(f, pct(f), "utilisé".into())],
            });
        }
        if self.noeud.is_some() {
            let f = |v: f64, m: f64| if m > 0.0 { (v / m) as f32 } else { 0.0 };
            blocs.push(Bloc {
                titre: "Réseau".into(),
                lignes: vec![
                    format!("↑ {}", debit(info.reseau_sortie)),
                    format!("↓ {}", debit(info.reseau_entree)),
                    "par rapport au max de l'heure".into(),
                ],
                cercles: vec![
                    (
                        f(info.reseau_sortie, info.reseau_sortie_max),
                        pct(f(info.reseau_sortie, info.reseau_sortie_max)),
                        "TX".into(),
                    ),
                    (
                        f(info.reseau_entree, info.reseau_entree_max),
                        pct(f(info.reseau_entree, info.reseau_entree_max)),
                        "RX".into(),
                    ),
                ],
            });
        }

        let largeur = ui.available_width();
        let max_col = ((largeur / 280.0).floor() as usize).max(1);
        let rangees = blocs.len().div_ceil(max_col).max(1);
        let colonnes = blocs.len().div_ceil(rangees).max(1);
        let lw = (largeur - ECART * (colonnes as f32 - 1.0)) / colonnes as f32;
        let mut menu_noeud: Option<Rect> = None;
        for rangee in blocs.chunks(colonnes) {
            let (rect, _) = ui.allocate_exact_size(vec2(largeur, H_BLOC), Sense::hover());
            let painter = ui.painter();
            for (i, b) in rangee.iter().enumerate() {
                let x = rect.left() + i as f32 * (lw + ECART);
                let r = Rect::from_min_size(pos2(x, rect.top()), vec2(lw, H_BLOC));
                panneau(painter, r, fond_tuile(false));
                if b.titre == noeud_nom.to_uppercase() && !b.cercles.is_empty() {
                    menu_noeud = Some(r);
                }
                let place_cercles = b.cercles.len() as f32 * 58.0;
                let lt = lw - place_cercles - 24.0;
                texte(
                    painter,
                    r.left_top() + vec2(12.0, 9.0),
                    Align2::LEFT_TOP,
                    &b.titre,
                    14.0,
                    TEXTE,
                    lt,
                );
                for (j, l) in b.lignes.iter().enumerate() {
                    let (taille_t, couleur) = if j == 0 {
                        (12.0, TEXTE_DOUX)
                    } else {
                        (11.0, TEXTE_FAIBLE)
                    };
                    texte(
                        painter,
                        r.left_top() + vec2(12.0, 30.0 + j as f32 * 14.0),
                        Align2::LEFT_TOP,
                        l,
                        taille_t,
                        couleur,
                        lt,
                    );
                }
                for (j, (f, t, legende)) in b.cercles.iter().enumerate() {
                    let cx = r.right() - 34.0 - (b.cercles.len() - 1 - j) as f32 * 58.0;
                    anneau(
                        painter,
                        pos2(cx, r.top() + 31.0),
                        21.0,
                        4.5,
                        *f,
                        accent,
                        t,
                        11.0,
                    );
                    texte(
                        painter,
                        pos2(cx, r.top() + 58.0),
                        Align2::CENTER_TOP,
                        legende,
                        10.0,
                        TEXTE_FAIBLE,
                        56.0,
                    );
                }
            }
            ui.add_space(ECART);
        }

        // Clic droit sur le bloc du nœud : éteindre / redémarrer.
        if let Some(r) = menu_noeud {
            let allumees = self
                .ressources
                .iter()
                .filter(|x| x.est_invite() && x.en_marche())
                .count();
            let mut choix: Option<&str> = None;
            ui.interact(r, ui.make_persistent_id("bloc_noeud"), Sense::click())
                .on_hover_text("Clic droit : éteindre ou redémarrer le nœud")
                .context_menu(|ui| {
                    ui.label(RichText::new(format!("Nœud {noeud_nom}")).strong());
                    ui.separator();
                    if ui.button("⏻  Éteindre le nœud…").clicked() {
                        choix = Some("shutdown");
                    }
                    if ui.button("↻  Redémarrer le nœud…").clicked() {
                        choix = Some("reboot");
                    }
                });
            if let Some(c) = choix {
                let verbe = if c == "reboot" {
                    "redémarrer"
                } else {
                    "éteindre"
                };
                let mut lignes = vec![(
                    format!("Voulez-vous vraiment {verbe} le nœud {noeud_nom} ?"),
                    TEXTE,
                )];
                if allumees > 0 {
                    lignes.push((format!("{allumees} machine(s) allumée(s) seront arrêtées proprement par Proxmox."), ORANGE));
                }
                if c == "shutdown" {
                    lignes.push((
                        "Il faudra le réveiller par Wake-on-LAN pour le rallumer.".into(),
                        TEXTE_DOUX,
                    ));
                }
                self.confirmation = Some(Confirmation {
                    titre: format!(
                        "{} le nœud",
                        if c == "reboot" {
                            "Redémarrer"
                        } else {
                            "Éteindre"
                        }
                    ),
                    lignes,
                    cible: Cible::Noeud(c.into()),
                    bloque: false,
                    libelle_ok: format!("Oui, {verbe}"),
                });
            }
        }
    }

    // ================= Grille des machines =================

    fn sections(&mut self, ui: &mut egui::Ui) {
        // Machines visibles, triées. Serveur éteint : seuls les équipements externes restent.
        let serveur_ok = !self.injoignable;
        let mut invites: Vec<Ressource> = self
            .ressources
            .iter()
            .filter(|r| serveur_ok && r.est_invite())
            .filter(|r| self.mode_edition || !self.machine(r.vmid.unwrap_or(0)).masque)
            .filter(|r| {
                let m = self.machine(r.vmid.unwrap_or(0));
                let id = r.vmid.unwrap_or(0).to_string();
                self.correspond(&[
                    &self.nom_affiche(r),
                    r.name.as_deref().unwrap_or(""),
                    &m.description,
                    &self.groupe(r),
                    &id,
                    &m.hote,
                ])
            })
            .cloned()
            .collect();
        invites.sort_by_key(|r| (self.machine(r.vmid.unwrap_or(0)).ordre, r.vmid));

        // Premier résultat de la recherche (Entrée) : premier lien, sinon SSH.
        self.premier_resultat = if self.recherche.trim().is_empty() {
            None
        } else {
            invites.iter().find(|r| r.en_marche()).map(|r| {
                let m = self.machine(r.vmid.unwrap_or(0));
                let d = m
                    .liens
                    .first()
                    .map(|l| Demande::Lien(l.url.clone()))
                    .unwrap_or(Demande::Ssh);
                PremierResultat::Machine(r.clone(), d)
            })
        };
        let equipements: Vec<Equipement> = self
            .cfg
            .equipements
            .iter()
            .filter(|e| self.correspond(&[e.nom_affiche(), &e.description, e.groupe(), &e.hote]))
            .cloned()
            .collect();
        if self.premier_resultat.is_none() && !self.recherche.trim().is_empty() {
            self.premier_resultat = equipements
                .first()
                .cloned()
                .map(PremierResultat::Equipement);
        }
        let (en_ligne, hors_ligne): (Vec<Ressource>, Vec<Ressource>) =
            invites.into_iter().partition(|r| r.en_marche());

        // Machines allumées, plugins et équipements, rangés par groupe.
        let mut items: Vec<(i32, String, Item)> = en_ligne
            .into_iter()
            .map(|r| {
                (
                    self.machine(r.vmid.unwrap_or(0)).ordre,
                    self.groupe(&r),
                    Item::Machine(r),
                )
            })
            .collect();
        for p in &self.cfg.plugins {
            let g = if p.groupe.is_empty() {
                "Plugins".to_string()
            } else {
                p.groupe.clone()
            };
            if serveur_ok && self.correspond(&[&p.nom, &g]) {
                items.push((p.ordre, g, Item::Plugin(p.clone())));
            }
        }
        for e in equipements {
            items.push((e.ordre, e.groupe().to_string(), Item::Equipement(e)));
        }
        items.sort_by_key(|(ordre, _, _)| *ordre);

        let mut groupes: Vec<String> = Vec::new();
        for (_, g, _) in &items {
            if !groupes.contains(g) {
                groupes.push(g.clone());
            }
        }
        for g in groupes {
            let membres: Vec<Item> = items
                .iter()
                .filter(|(_, gi, _)| *gi == g)
                .map(|(_, _, i)| i.clone())
                .collect();
            titre_section(ui, &g);
            self.grille(ui, &membres, 0);
        }

        if !self.recherche.trim().is_empty() && items.is_empty() && hors_ligne.is_empty() {
            ui.add_space(20.0);
            ui.label(
                RichText::new(format!("Aucun résultat pour « {} »", self.recherche.trim()))
                    .color(TEXTE_DOUX),
            );
        }

        if !hors_ligne.is_empty() {
            titre_section(ui, "Hors ligne");
            let items: Vec<Item> = hors_ligne.into_iter().map(Item::Machine).collect();
            self.grille(ui, &items, 1);
        }
    }

    fn deplie(&self, item: &Item) -> bool {
        matches!(item, Item::Machine(r) if self.deplies.contains(&r.vmid.unwrap_or(0)))
    }

    fn hauteur_item(&self, item: &Item, largeur: f32) -> f32 {
        match item {
            Item::Plugin(p) => {
                H_ENTETE_TUILE
                    + match self.contenus.get(&p.id) {
                        Some(Ok(c)) => plugins::hauteur(c),
                        _ => 40.0,
                    }
            }
            Item::Equipement(e) => {
                H_ENTETE_TUILE
                    + match self.etats_equipements.get(&e.id).map(|s| &s.mesures) {
                        Some(Some(Ok(_))) => 2.0 * H_RANGEE_STATS + 6.0,
                        Some(Some(Err(_))) => H_RANGEE_STATS,
                        _ => 0.0,
                    }
            }
            Item::Machine(r) => {
                let m = self.machine(r.vmid.unwrap_or(0));
                let mut h = H_ENTETE_TUILE;
                if r.en_marche() {
                    h += H_RANGEE_STATS + 6.0;
                    if m.widget.is_some_and(|w| !w.genre.is_empty()) {
                        h += H_RANGEE_STATS;
                    }
                }
                if self.deplie(item) {
                    h += H_DEPLIE_GRAPHES
                        + H_DEPLIE_ACTIONS
                        + hauteur_notes(&m.notes, largeur)
                        + 8.0;
                }
                h
            }
        }
    }

    /// Grille de tuiles. Une tuile dépliée prend toute la largeur.
    /// `bonus` ajoute des colonnes (tuiles compactes de la section Hors ligne).
    fn grille(&mut self, ui: &mut egui::Ui, items: &[Item], bonus: usize) {
        let largeur = ui.available_width();
        let base = if largeur >= 1050.0 {
            3
        } else if largeur >= 680.0 {
            2
        } else {
            1
        };
        let colonnes = base + if base > 1 { bonus } else { 0 };
        let lt = (largeur - ECART * (colonnes as f32 - 1.0)) / colonnes as f32;

        let mut rangee: Vec<Item> = Vec::new();
        let mut i = 0;
        while i < items.len() || !rangee.is_empty() {
            let item = items.get(i);
            let seule = item.is_some_and(|it| self.deplie(it));
            // Vider la rangée si elle est pleine, si on arrive au bout, ou avant une tuile dépliée.
            if !rangee.is_empty() && (rangee.len() == colonnes || item.is_none() || seule) {
                let h = rangee
                    .iter()
                    .map(|it| self.hauteur_item(it, lt))
                    .fold(0.0, f32::max);
                let (rect, _) = ui.allocate_exact_size(vec2(largeur, h), Sense::hover());
                for (k, it) in rangee.drain(..).enumerate() {
                    let zone = Rect::from_min_size(
                        pos2(rect.left() + k as f32 * (lt + ECART), rect.top()),
                        vec2(lt, h),
                    );
                    self.dessiner_item(ui, zone, &it);
                }
                ui.add_space(ECART);
                continue;
            }
            let Some(item) = item else { break };
            if seule {
                let h = self.hauteur_item(item, largeur);
                let (rect, _) = ui.allocate_exact_size(vec2(largeur, h), Sense::hover());
                self.dessiner_item(ui, rect, item);
                ui.add_space(ECART);
            } else {
                rangee.push(item.clone());
            }
            i += 1;
        }
    }

    fn dessiner_item(&mut self, ui: &mut egui::Ui, rect: Rect, item: &Item) {
        match item {
            Item::Machine(r) => self.tuile(ui, rect, r),
            Item::Plugin(p) => self.tuile_plugin(ui, rect, p),
            Item::Equipement(e) => self.tuile_equipement(ui, rect, e),
        }
    }

    /// Icône (ou initiale colorée) dans un carré de 32 px.
    fn dessiner_icone(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        zone: Rect,
        source: &str,
        nom: &str,
        actif: bool,
    ) {
        let teinte = if actif {
            Color32::WHITE
        } else {
            Color32::from_gray(150)
        };
        match self.icones.obtenir(ui.ctx(), source) {
            Some(t) => {
                painter.image(
                    t.id(),
                    zone,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    teinte,
                );
            }
            None => {
                let c = couleur_de(nom);
                painter.circle_filled(
                    zone.center(),
                    15.0,
                    if actif { c } else { c.gamma_multiply(0.5) },
                );
                let initiale = nom.chars().next().unwrap_or('?').to_uppercase().to_string();
                painter.text(
                    zone.center(),
                    Align2::CENTER_CENTER,
                    initiale,
                    FontId::proportional(16.0),
                    Color32::WHITE,
                );
            }
        }
    }

    fn tuile(&mut self, ui: &mut egui::Ui, rect: Rect, r: &Ressource) {
        let vmid = r.vmid.unwrap_or(0);
        let m = self.machine(vmid);
        let nom = self.nom_affiche(r);
        let actif = r.en_marche();
        let deplie = self.deplies.contains(&vmid);
        let accent = self.accent();

        let sens = if self.mode_edition {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let rep = ui
            .interact(rect, ui.make_persistent_id(("tuile", vmid)), sens)
            .on_hover_cursor(if self.mode_edition {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::PointingHand
            });
        let groupe_reel = self.groupe(r);
        self.zones.push((Cle::Machine(vmid), rect, groupe_reel));
        if rep.drag_started() {
            self.glisse = Some(Cle::Machine(vmid));
        }
        let painter = ui.painter_at(rect);

        // Fond
        let mut fill = fond_tuile(rep.hovered());
        if !actif || m.masque {
            fill = fill.gamma_multiply(0.75);
        }
        panneau(&painter, rect, fill);

        // Icône
        let source = if m.icone.is_empty() {
            icones::deviner(r.name.as_deref().unwrap_or(""), &r.genre)
        } else {
            m.icone.clone()
        };
        let zone_icone = Rect::from_min_size(rect.left_top() + vec2(12.0, 13.0), vec2(32.0, 32.0));
        self.dessiner_icone(ui, &painter, zone_icone, &source, &nom, actif);

        // Badge d'état en haut à droite
        let (etiquette, couleur) = match (actif, m.masque) {
            (_, true) => ("MASQUÉE", TEXTE_FAIBLE),
            (true, _) => ("EN MARCHE", VERT),
            (false, _) => ("ARRÊTÉE", TEXTE_FAIBLE),
        };
        let mut badge = dessiner_badge(&painter, rect, etiquette, couleur);
        if actif
            && self.cfg.serveur.latence_services
            && let Some(l) = self.latences.get(&vmid)
        {
            let (t, c) = match l {
                Some(ms) if *ms < 300 => (format!("{ms} ms"), VERT),
                Some(ms) if *ms < 1000 => (format!("{ms} ms"), ORANGE),
                Some(ms) => (format!("{ms} ms"), ROUGE),
                None => ("HORS SERVICE".into(), ROUGE),
            };
            let b2 = dessiner_badge_a(&painter, badge.left() - 5.0, rect.top() + 6.0, &t, c);
            badge = badge.union(b2);
        }

        // Chevron pour déplier
        let zone_chevron = Rect::from_center_size(
            pos2(rect.right() - 20.0, rect.top() + 38.0),
            vec2(22.0, 18.0),
        );
        let rep_chevron = ui
            .interact(
                zone_chevron,
                ui.make_persistent_id(("chevron", vmid)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if deplie {
                "Replier"
            } else {
                "Plus d'informations"
            });
        chevron(
            &painter,
            zone_chevron.center(),
            deplie,
            if rep_chevron.hovered() {
                TEXTE
            } else {
                TEXTE_FAIBLE
            },
        );

        // Nom, type et description
        let largeur_texte = rect.width() - 64.0 - badge.width();
        let genre = if r.genre == "lxc" { "CT" } else { "VM" };
        let lnom = texte(
            &painter,
            rect.left_top() + vec2(54.0, 13.0),
            Align2::LEFT_TOP,
            &nom,
            15.0,
            TEXTE,
            largeur_texte,
        );
        texte(
            &painter,
            pos2(lnom.right() + 6.0, lnom.center().y),
            Align2::LEFT_CENTER,
            &format!("{genre} {vmid}{}", if m.critique { "  🔒" } else { "" }),
            11.0,
            TEXTE_FAIBLE,
            80.0,
        );
        let description = if !m.description.is_empty() {
            m.description.clone()
        } else if actif {
            format!("Allumée depuis {}", duree(r.uptime.unwrap_or(0)))
        } else {
            "Clic droit pour démarrer".into()
        };
        texte(
            &painter,
            rect.left_top() + vec2(54.0, 33.0),
            Align2::LEFT_TOP,
            &description,
            12.0,
            TEXTE_DOUX,
            rect.width() - 96.0,
        );

        // Barres CPU / RAM / Disque, puis les stats du service
        let mut y = rect.top() + H_ENTETE_TUILE;
        if actif {
            let disque = if r.genre == "qemu" && r.disk.unwrap_or(0) == 0 {
                (None, taille(r.maxdisk.unwrap_or(0) as f64))
            } else {
                let f = fraction(r.disk.unwrap_or(0), r.maxdisk.unwrap_or(0));
                (Some(f), format!("{:.1}%", f * 100.0))
            };
            let cpu = r.cpu.unwrap_or(0.0) as f32;
            let mem = fraction(r.mem.unwrap_or(0), r.maxmem.unwrap_or(0));
            let barres = [
                ("CPU", Some(cpu), format!("{:.1}%", cpu * 100.0)),
                ("RAM", Some(mem), format!("{:.1}%", mem * 100.0)),
                ("Disque", disque.0, disque.1),
            ];
            rangee_barres(&painter, rect, y, &barres, accent);
            y += H_RANGEE_STATS + 6.0;
            if m.widget.as_ref().is_some_and(|w| !w.genre.is_empty()) {
                match self.stats.get(&vmid) {
                    Some(Ok(s)) => rangee_cases(&painter, rect, y, s),
                    Some(Err(e)) => {
                        rangee_cases(&painter, rect, y, &[(format!("⚠ {e}"), "WIDGET".into())])
                    }
                    None => rangee_cases(&painter, rect, y, &[("…".into(), "CHARGEMENT".into())]),
                }
                y += H_RANGEE_STATS;
            }
        }

        // Partie dépliée
        let mut demande = None;
        if deplie {
            demande = self.partie_depliee(ui, &painter, rect, y, r, &m);
        }

        // Info-bulle et clics
        let action_clic = if self.mode_edition {
            "Clic : modifier"
        } else if !actif {
            "Clic droit : démarrer, modifier…"
        } else if !m.liens.is_empty() {
            "Clic : ouvrir le lien"
        } else {
            "Clic : SSH"
        };
        let rep = rep.on_hover_text(format!("{action_clic}\nClic droit : actions"));

        if rep_chevron.clicked() {
            if deplie {
                self.deplies.remove(&vmid);
            } else {
                self.deplies.insert(vmid);
            }
        } else if rep.clicked() {
            demande = if self.mode_edition {
                Some(Demande::Modifier)
            } else if !actif {
                self.message(format!("{nom} est arrêtée : clic droit → Démarrer"));
                None
            } else if let Some(l) = m.liens.first() {
                Some(Demande::Lien(l.url.clone()))
            } else {
                Some(Demande::Ssh)
            };
        }
        rep.context_menu(|ui| {
            ui.label(RichText::new(format!("{nom} · {genre} {vmid}")).strong());
            ui.separator();
            menu_actions(ui, actif, &m, &mut demande);
            ui.separator();
            if ui.button("✏  Modifier…").clicked() {
                demande = Some(Demande::Modifier);
            }
            if ui
                .button(if m.masque {
                    "👁  Afficher"
                } else {
                    "🚫  Masquer"
                })
                .clicked()
            {
                demande = Some(Demande::BasculerMasque);
            }
        });
        if let Some(d) = demande {
            self.executer(r, d);
        }
        self.marquer_glisser(&painter, rect, Cle::Machine(vmid), ui.ctx());
    }

    /// Graphiques, détails, actions rapides et notes d'une tuile dépliée.
    fn partie_depliee(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        y: f32,
        r: &Ressource,
        m: &Machine,
    ) -> Option<Demande> {
        let accent = self.accent();
        let vmid = r.vmid.unwrap_or(0);
        let (x0, l) = (rect.left() + 12.0, rect.width() - 24.0);
        let mut y = y + 4.0;
        painter.line_segment(
            [pos2(x0, y), pos2(x0 + l, y)],
            egui::Stroke::new(1.0, Color32::from_white_alpha(18)),
        );
        y += 8.0;

        let details = self.details.get(&vmid);
        let histo = match details {
            Some(Ok(d)) => d.historique.clone(),
            _ => Vec::new(),
        };

        // Trois graphiques (60 %) + détails (40 %)
        let lg = l * 0.62;
        let lc = (lg - 2.0 * 8.0) / 3.0;
        let max_net = histo
            .iter()
            .map(|p| p.netin.max(p.netout))
            .fold(1.0, f64::max);
        // CPU et RAM mis à l'échelle du pic de l'heure (au moins 10 %), pour que
        // les variations restent visibles quand la charge est faible.
        let echelle = |v: Vec<f32>| {
            let m = (v.iter().cloned().fold(0.0, f32::max) * 1.25).max(0.10);
            v.into_iter().map(|x| x / m).collect::<Vec<f32>>()
        };
        let series: [(&str, Vec<f32>, String); 3] = [
            (
                "CPU",
                echelle(histo.iter().map(|p| p.cpu as f32).collect()),
                format!("{:.1}%", r.cpu.unwrap_or(0.0) * 100.0),
            ),
            (
                "RAM",
                echelle(histo.iter().map(|p| p.mem as f32).collect()),
                format!(
                    "{:.0}%",
                    fraction(r.mem.unwrap_or(0), r.maxmem.unwrap_or(0)) * 100.0
                ),
            ),
            (
                "Réseau",
                histo
                    .iter()
                    .map(|p| (p.netin.max(p.netout) / max_net) as f32)
                    .collect(),
                histo
                    .last()
                    .map(|p| debit(p.netin + p.netout))
                    .unwrap_or_default(),
            ),
        ];
        for (k, (titre, valeurs, actuel)) in series.iter().enumerate() {
            let zx = x0 + k as f32 * (lc + 8.0);
            texte(
                painter,
                pos2(zx, y),
                Align2::LEFT_TOP,
                titre,
                11.5,
                TEXTE_DOUX,
                lc / 2.0,
            );
            texte(
                painter,
                pos2(zx + lc, y),
                Align2::RIGHT_TOP,
                actuel,
                11.5,
                TEXTE,
                lc / 2.0,
            );
            courbe(
                painter,
                Rect::from_min_size(pos2(zx, y + 18.0), vec2(lc, H_DEPLIE_GRAPHES - 30.0)),
                valeurs,
                accent,
            );
        }
        if histo.is_empty() {
            let message = match details {
                Some(Err(e)) => format!("⚠ {e}"),
                Some(Ok(_)) => "Pas d'historique pour l'instant".into(),
                None => "Chargement de l'historique…".into(),
            };
            texte(
                painter,
                pos2(x0, y + H_DEPLIE_GRAPHES - 10.0),
                Align2::LEFT_BOTTOM,
                &message,
                11.0,
                TEXTE_FAIBLE,
                lg,
            );
        }

        // Détails
        let dx = x0 + lg + 16.0;
        let dl = l - lg - 16.0;
        let (systeme, ips) = match details {
            Some(Ok(d)) => (nom_systeme(&d.systeme), d.ips.join(", ")),
            _ => (String::new(), String::new()),
        };
        let ip = if !ips.is_empty() {
            ips
        } else if !m.hote.is_empty() {
            m.hote.clone()
        } else {
            "—".into()
        };
        let lignes = [
            (
                "Système",
                if systeme.is_empty() {
                    "—".to_string()
                } else {
                    systeme
                },
            ),
            ("Adresse IP", ip),
            ("Cœurs", format!("{:.0}", r.maxcpu.unwrap_or(0.0))),
            (
                "Mémoire",
                format!(
                    "{} / {}",
                    taille(r.mem.unwrap_or(0) as f64),
                    taille(r.maxmem.unwrap_or(0) as f64)
                ),
            ),
            (
                "Réseau total",
                format!(
                    "↓ {}  ↑ {}",
                    taille(r.netin.unwrap_or(0) as f64),
                    taille(r.netout.unwrap_or(0) as f64)
                ),
            ),
        ];
        for (k, (lib, val)) in lignes.iter().enumerate() {
            let ly = y + k as f32 * 18.0;
            texte(
                painter,
                pos2(dx, ly),
                Align2::LEFT_TOP,
                lib,
                12.0,
                TEXTE_DOUX,
                dl * 0.4,
            );
            texte(
                painter,
                pos2(dx + dl, ly),
                Align2::RIGHT_TOP,
                val,
                12.0,
                TEXTE,
                dl * 0.6,
            );
        }
        y += H_DEPLIE_GRAPHES;

        // Actions rapides
        let mut demande = None;
        let actif = r.en_marche();
        let mut boutons: Vec<(String, Demande)> = Vec::new();
        if actif {
            boutons.push(("⏹ Arrêter".into(), Demande::Alimentation(Action::Arreter)));
            boutons.push((
                "↻ Redémarrer".into(),
                Demande::Alimentation(Action::Redemarrer),
            ));
        } else {
            boutons.push(("▶ Démarrer".into(), Demande::Alimentation(Action::Demarrer)));
        }
        boutons.push(("⌨ SSH".into(), Demande::Ssh));
        boutons.push(("🖥 Console".into(), Demande::Console));
        for lien in &m.liens {
            let t = if lien.nom.is_empty() {
                "Lien".to_string()
            } else {
                lien.nom.clone()
            };
            boutons.push((format!("🔗 {t}"), Demande::Lien(lien.url.clone())));
        }
        boutons.push(("✏ Modifier".into(), Demande::Modifier));
        let mut bx = x0;
        for (t, d) in boutons {
            let w = (t.chars().count() as f32 * 7.2 + 22.0).max(60.0);
            if bx + w > x0 + l {
                break;
            }
            let zone = Rect::from_min_size(pos2(bx, y + 4.0), vec2(w, 28.0));
            // Bouton dessiné à la main : `ui.put` déplacerait le curseur de mise en page.
            let rep = ui
                .interact(
                    zone,
                    ui.make_persistent_id(("action", vmid, &t)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let fond = if rep.hovered() {
                Color32::from_white_alpha(26)
            } else {
                Color32::from_white_alpha(10)
            };
            painter.rect_filled(zone, CornerRadius::same(5), fond);
            painter.rect_stroke(
                zone,
                CornerRadius::same(5),
                egui::Stroke::new(1.0, Color32::from_white_alpha(16)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                zone.center(),
                Align2::CENTER_CENTER,
                &t,
                FontId::proportional(12.5),
                TEXTE,
            );
            if rep.clicked() {
                demande = Some(d);
            }
            bx += w + 6.0;
        }
        y += H_DEPLIE_ACTIONS;

        // Notes
        if !m.notes.trim().is_empty() {
            texte(
                painter,
                pos2(x0, y),
                Align2::LEFT_TOP,
                "Notes",
                11.5,
                TEXTE_DOUX,
                l,
            );
            let mut job = egui::text::LayoutJob::single_section(
                m.notes.clone(),
                egui::TextFormat::simple(FontId::proportional(12.5), TEXTE),
            );
            job.wrap.max_width = l;
            job.wrap.max_rows = 8;
            let galley = painter.layout_job(job);
            painter.galley(pos2(x0, y + 18.0), galley, TEXTE);
        }
        demande
    }

    fn tuile_plugin(&mut self, ui: &mut egui::Ui, rect: Rect, p: &Plugin) {
        let accent = self.accent();
        let sens = if self.mode_edition {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let rep = ui.interact(rect, ui.make_persistent_id(("plugin", p.id)), sens);
        let groupe = if p.groupe.is_empty() {
            "Plugins".to_string()
        } else {
            p.groupe.clone()
        };
        self.zones.push((Cle::Plugin(p.id), rect, groupe));
        if rep.drag_started() {
            self.glisse = Some(Cle::Plugin(p.id));
        }
        let painter = ui.painter_at(rect);
        panneau(&painter, rect, fond_tuile(rep.hovered()));

        let contenu = self.contenus.get(&p.id).cloned();
        let (titre, sous_titre) = match &contenu {
            Some(Ok(c)) => (
                c.titre.clone().unwrap_or_else(|| p.nom.clone()),
                c.sous_titre.clone().unwrap_or_default(),
            ),
            _ => (p.nom.clone(), String::new()),
        };
        let zone_icone = Rect::from_min_size(rect.left_top() + vec2(12.0, 13.0), vec2(32.0, 32.0));
        self.dessiner_icone(ui, &painter, zone_icone, &p.icone, &titre, true);

        let badge = match &contenu {
            Some(Ok(Contenu { badge: Some(b), .. })) => dessiner_badge(
                &painter,
                rect,
                &b.texte,
                plugins::couleur(Some(&b.couleur), accent),
            ),
            Some(Err(_)) => dessiner_badge(&painter, rect, "ERREUR", ORANGE),
            _ => Rect::NOTHING,
        };
        let lt = rect.width() - 66.0 - badge.width().max(0.0);
        texte(
            &painter,
            rect.left_top() + vec2(54.0, 13.0),
            Align2::LEFT_TOP,
            &titre,
            15.0,
            TEXTE,
            lt,
        );
        texte(
            &painter,
            rect.left_top() + vec2(54.0, 33.0),
            Align2::LEFT_TOP,
            &sous_titre,
            12.0,
            TEXTE_DOUX,
            rect.width() - 66.0,
        );

        let corps = Rect::from_min_max(
            pos2(rect.left(), rect.top() + H_ENTETE_TUILE),
            rect.right_bottom(),
        );
        match &contenu {
            Some(Ok(c)) => plugins::dessiner(&painter, corps, c, accent),
            Some(Err(e)) => {
                texte(
                    &painter,
                    corps.left_top() + vec2(12.0, 4.0),
                    Align2::LEFT_TOP,
                    &format!("⚠ {e}"),
                    12.0,
                    ORANGE,
                    rect.width() - 24.0,
                );
            }
            None => {
                texte(
                    &painter,
                    corps.left_top() + vec2(12.0, 4.0),
                    Align2::LEFT_TOP,
                    "Chargement…",
                    12.0,
                    TEXTE_FAIBLE,
                    rect.width() - 24.0,
                );
            }
        }

        let rep = rep.on_hover_text("Clic droit : rafraîchir, modifier");
        let mut action = 0;
        rep.context_menu(|ui| {
            ui.label(RichText::new(&p.nom).strong());
            ui.separator();
            if ui.button("⟳  Rafraîchir").clicked() {
                action = 1;
            }
            if ui.button("✏  Modifier…").clicked() {
                action = 2;
            }
        });
        if rep.clicked() && self.mode_edition {
            action = 2;
        }
        match action {
            1 => {
                let _ = self.tx.send(Commande::RafraichirPlugin(p.id));
            }
            2 => self.edition_plugin = Some(EditionPlugin::new(p.clone())),
            _ => {}
        }
        self.marquer_glisser(&painter, rect, Cle::Plugin(p.id), ui.ctx());
    }

    // ================= Équipements externes =================

    /// Clic sur la tuile : premier lien, sinon SSH.
    fn ouvrir_equipement(&mut self, e: &Equipement) {
        match e.liens.iter().find(|l| !l.url.trim().is_empty()) {
            Some(l) => {
                let r = actions::ouvrir_lien(l.url.trim());
                self.resultat(r);
            }
            None => self.ssh_equipement(e),
        }
    }

    fn ssh_equipement(&mut self, e: &Equipement) {
        if !equipements::hote_valide(&e.hote) {
            self.message(format!("Adresse invalide pour {}", e.nom_affiche()));
            return;
        }
        let utilisateur = if e.ssh_utilisateur.trim().is_empty() {
            &self.cfg.serveur.ssh_utilisateur_defaut
        } else {
            &e.ssh_utilisateur
        };
        let r = actions::ouvrir_ssh(
            utilisateur.trim(),
            equipements::hote_propre(&e.hote),
            e.ssh_port,
        );
        self.resultat(r);
    }

    fn tuile_equipement(&mut self, ui: &mut egui::Ui, rect: Rect, e: &Equipement) {
        let accent = self.accent();
        let nom = e.nom_affiche().to_string();
        let sens = if self.mode_edition {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let rep = ui
            .interact(rect, ui.make_persistent_id(("equipement", e.id)), sens)
            .on_hover_cursor(if self.mode_edition {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::PointingHand
            });
        let cle = Cle::Equipement(e.id);
        self.zones.push((cle, rect, e.groupe().to_string()));
        if rep.drag_started() {
            self.glisse = Some(cle);
        }

        let etat = self.etats_equipements.get(&e.id).cloned();
        let eteint = etat.as_ref().is_some_and(|s| !s.en_ligne);
        let painter = ui.painter_at(rect);
        let mut fill = fond_tuile(rep.hovered());
        if eteint {
            fill = fill.gamma_multiply(0.75);
        }
        panneau(&painter, rect, fill);

        let icone = if e.icone.trim().is_empty() {
            icones::deviner(&nom, "")
        } else {
            e.icone.trim().to_string()
        };
        let zone_icone = Rect::from_min_size(rect.left_top() + vec2(12.0, 13.0), vec2(32.0, 32.0));
        self.dessiner_icone(ui, &painter, zone_icone, &icone, &nom, !eteint);

        let (etiquette, couleur) = match &etat {
            None => ("…", TEXTE_FAIBLE),
            Some(s) if s.en_ligne => ("EN LIGNE", VERT),
            Some(_) => ("HORS LIGNE", ROUGE),
        };
        let badge = dessiner_badge(&painter, rect, etiquette, couleur);
        texte(
            &painter,
            rect.left_top() + vec2(54.0, 13.0),
            Align2::LEFT_TOP,
            &nom,
            15.0,
            TEXTE,
            rect.width() - 66.0 - badge.width(),
        );
        let description = if e.description.trim().is_empty() {
            equipements::hote_propre(&e.hote)
        } else {
            &e.description
        };
        texte(
            &painter,
            rect.left_top() + vec2(54.0, 33.0),
            Align2::LEFT_TOP,
            description,
            12.0,
            TEXTE_DOUX,
            rect.width() - 66.0,
        );

        let y = rect.top() + H_ENTETE_TUILE;
        match etat.and_then(|s| s.mesures) {
            Some(Ok(m)) => {
                let barre = |libelle, v: Option<f64>| match v {
                    Some(v) => (libelle, Some((v / 100.0) as f32), format!("{v:.1}%")),
                    None => (libelle, None, "—".to_string()),
                };
                let barres = [
                    barre("CPU", m.cpu),
                    barre("RAM", m.memoire),
                    barre("Disque", m.disque),
                ];
                rangee_barres(&painter, rect, y, &barres, accent);
                let ou_tiret = |t: Option<String>| t.unwrap_or_else(|| "—".into());
                let cases = [
                    (
                        ou_tiret(m.temperature.map(|t| format!("{t:.0} °C"))),
                        "TEMPÉRATURE".to_string(),
                    ),
                    (ou_tiret(m.uptime_s.map(duree)), "ALLUMÉ DEPUIS".into()),
                    (
                        ou_tiret(m.charge.map(|c| format!("{c:.2}"))),
                        "CHARGE".into(),
                    ),
                ];
                rangee_cases(&painter, rect, y + H_RANGEE_STATS + 6.0, &cases);
            }
            Some(Err(err)) => {
                rangee_cases(&painter, rect, y, &[(format!("⚠ {err}"), "MESURES".into())]);
            }
            None => {}
        }

        let a_un_lien = e.liens.iter().any(|l| !l.url.trim().is_empty());
        let rep = rep.on_hover_text(format!(
            "{}\nClic droit : actions",
            if self.mode_edition {
                "Clic : modifier"
            } else if a_un_lien {
                "Clic : ouvrir le lien"
            } else {
                "Clic : SSH"
            }
        ));
        let (mut ouvrir, mut ssh, mut reveiller, mut modifier) = (false, false, false, false);
        let mut lien = None;
        if rep.clicked() {
            if self.mode_edition {
                modifier = true;
            } else {
                ouvrir = true;
            }
        }
        rep.context_menu(|ui| {
            ui.label(RichText::new(&nom).strong());
            ui.separator();
            for l in e.liens.iter().filter(|l| !l.url.trim().is_empty()) {
                let titre = if l.nom.is_empty() { &l.url } else { &l.nom };
                if ui.button(format!("🔗  {titre}")).clicked() {
                    lien = Some(l.url.trim().to_string());
                }
            }
            if ui.button("⌨  SSH").clicked() {
                ssh = true;
            }
            if !e.mac.trim().is_empty() && ui.button("⚡  Réveiller").clicked() {
                reveiller = true;
            }
            ui.separator();
            if ui.button("⟳  Rafraîchir").clicked() {
                let _ = self.tx.send(Commande::RafraichirEquipement(e.id));
            }
            if ui.button("✏  Modifier…").clicked() {
                modifier = true;
            }
        });
        if let Some(url) = lien {
            let r = actions::ouvrir_lien(&url);
            self.resultat(r);
        } else if ouvrir {
            self.ouvrir_equipement(e);
        } else if ssh {
            self.ssh_equipement(e);
        } else if reveiller {
            match wol::reveiller(&e.mac, &self.cfg.serveur.broadcast_wol) {
                Ok(()) => self.message(format!("Paquet Wake-on-LAN envoyé à {nom}")),
                Err(err) => self.erreur = Some(format!("Réveil de {nom} : {err}")),
            }
        } else if modifier {
            self.edition_equipement = Some(EditionEquipement {
                equipement: e.clone(),
                confirmer: false,
            });
        }
        self.marquer_glisser(&painter, rect, cle, ui.ctx());
    }

    fn fenetre_equipement(&mut self, ctx: &egui::Context) {
        let Some(ed) = &mut self.edition_equipement else {
            return;
        };
        let (mut fermer, mut enregistrer, mut supprimer) = (false, false, false);
        let ssh_defaut = &self.cfg.serveur.ssh_utilisateur_defaut;
        let e = &mut ed.equipement;
        let nouveau = e.id == 0;
        egui::Window::new(if nouveau {
            "Ajouter un équipement externe"
        } else {
            "Modifier l'équipement"
        })
        .id(egui::Id::unique("fenetre_equipement"))
        .vscroll(true)
        .default_height((ctx.content_rect().height() - 120.0).min(604.0))
        .max_height(ctx.content_rect().height() - 120.0)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(cadre_fenetre(ctx))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            ui.set_min_width(560.0);
            if nouveau {
                ui.label(
                    RichText::new("Un appareil du réseau que Proxmox ne gère pas : Raspberry Pi, NAS, box…")
                        .color(TEXTE_DOUX),
                );
            }
            egui::Grid::new("equipement")
                .num_columns(2)
                .min_col_width(140.0)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    let champ = |ui: &mut egui::Ui, libelle: &str, v: &mut String, aide: &str| {
                        ui.label(libelle);
                        ui.add(egui::TextEdit::singleline(v).desired_width(380.0).hint_text(aide));
                        ui.end_row();
                    };
                    champ(ui, "Nom", &mut e.nom, "Raspberry Pi");
                    champ(ui, "Adresse IP ou nom *", &mut e.hote, "192.168.1.x ou raspberrypi.local");
                    champ(ui, "Description", &mut e.description, "vide = l'adresse");
                    ui.label("Icône");
                    champ_fichier(
                        ui,
                        &mut e.icone,
                        "vide = devinée d'après le nom",
                        &[("Images", &["png", "jpg", "jpeg", "webp"])],
                    );
                    ui.end_row();
                    champ(ui, "Groupe", &mut e.groupe, config::GROUPE_EQUIPEMENTS);
                    champ(
                        ui,
                        "Utilisateur SSH",
                        &mut e.ssh_utilisateur,
                        &format!("par défaut : {ssh_defaut}"),
                    );
                    ui.label("Port SSH");
                    ui.add(egui::DragValue::new(&mut e.ssh_port).range(0..=65535))
                        .on_hover_text("0 = port 22");
                    ui.end_row();
                    champ(
                        ui,
                        "Adresse MAC",
                        &mut e.mac,
                        "facultatif, pour le réveil Wake-on-LAN",
                    );
                });

            ui.separator();
            ui.checkbox(&mut e.mesures, "Afficher processeur, mémoire, disque et température");
            if e.mesures {
                ui.horizontal(|ui| {
                    ui.label("Port de Glances");
                    ui.add(egui::DragValue::new(&mut e.mesures_port).range(1..=65535));
                });
                ui.label(
                    RichText::new("Glances doit être installé sur l'appareil : voir « Équipements externes » dans le README.")
                        .weak()
                        .size(11.5),
                );
            }

            ui.separator();
            ui.label(RichText::new("Liens").strong());
            ui.label(RichText::new("Le premier lien s'ouvre au clic sur la tuile ; sans lien, le clic ouvre SSH.").weak());
            let mut a_supprimer = None;
            for (i, l) in e.liens.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut l.nom).hint_text("Nom").desired_width(120.0));
                    ui.add(egui::TextEdit::singleline(&mut l.url).hint_text("http://…").desired_width(340.0));
                    if ui.button("🗑").clicked() {
                        a_supprimer = Some(i);
                    }
                });
            }
            if let Some(i) = a_supprimer {
                e.liens.remove(i);
            }
            if ui.button("➕ Ajouter un lien").clicked() {
                e.liens.push(Lien::default());
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let valide = equipements::hote_valide(&e.hote);
                if ui
                    .add_enabled(valide, egui::Button::new("Enregistrer"))
                    .on_disabled_hover_text("Indique d'abord une adresse valide")
                    .clicked()
                {
                    enregistrer = true;
                }
                if ui.button("Annuler").clicked() {
                    fermer = true;
                }
                if !nouveau {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let texte = if ed.confirmer {
                            "Confirmer la suppression"
                        } else {
                            "🗑 Supprimer"
                        };
                        if ui.button(RichText::new(texte).color(ORANGE)).clicked() {
                            if ed.confirmer {
                                supprimer = true;
                            } else {
                                ed.confirmer = true;
                            }
                        }
                    });
                }
            });
        });
        if !(enregistrer || supprimer || fermer) {
            return;
        }
        let Some(EditionEquipement {
            equipement: mut e, ..
        }) = self.edition_equipement.take()
        else {
            return;
        };
        if enregistrer {
            if e.id == 0 {
                e.id = self.cfg.nouvel_id_equipement();
                self.cfg.equipements.push(e.clone());
            } else if let Some(x) = self.cfg.equipements.iter_mut().find(|x| x.id == e.id) {
                *x = e.clone();
            }
        } else if supprimer {
            self.cfg.equipements.retain(|x| x.id != e.id);
            self.message(format!("« {} » supprimé", e.nom_affiche()));
        } else {
            return;
        }
        self.etats_equipements.remove(&e.id);
        self.enregistrer_config();
        self.reconfigurer();
    }

    // ================= Fenêtres =================

    fn fenetre_confirmation(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.confirmation else { return };
        let mut choix = None;
        egui::Window::new(&c.titre)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(cadre_fenetre(ctx))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                ui.set_min_width(460.0);
                for (texte, couleur) in &c.lignes {
                    ui.label(RichText::new(texte).color(*couleur));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if c.bloque {
                        if ui.button("Compris").clicked() {
                            choix = Some(false);
                        }
                    } else {
                        if ui.button(&c.libelle_ok).clicked() {
                            choix = Some(true);
                        }
                        if ui.button("Annuler").clicked() {
                            choix = Some(false);
                        }
                    }
                });
            });
        match choix {
            Some(true) => {
                if let Some(c) = self.confirmation.take() {
                    self.envoyer(c.cible);
                }
            }
            Some(false) => self.confirmation = None,
            None => {}
        }
    }

    fn fenetre_machine(&mut self, ctx: &egui::Context) {
        let Some(ed) = &mut self.edition else { return };
        let (mut fermer, mut enregistrer) = (false, false);
        let m = &mut ed.machine;
        egui::Window::new(format!("Modifier la machine {}", m.vmid))
            .vscroll(true)
            .max_height(ctx.content_rect().height() - 120.0)
            .collapsible(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(cadre_fenetre(ctx))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                egui::Grid::new("machine").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label("Nom affiché");
                    ui.add(egui::TextEdit::singleline(&mut m.nom).hint_text("nom Proxmox"));
                    ui.end_row();
                    ui.label("Description");
                    ui.text_edit_singleline(&mut m.description);
                    ui.end_row();
                    ui.label("Icône");
                    ui.add(egui::TextEdit::singleline(&mut m.icone).hint_text("immich, pi-hole… ou URL / chemin"))
                        .on_hover_text("Nom de la bibliothèque dashboard-icons (comme Homepage), URL d'une image ou chemin d'un fichier PNG/JPEG");
                    ui.end_row();
                    ui.label("Groupe");
                    ui.text_edit_singleline(&mut m.groupe);
                    ui.end_row();
                    ui.label("Ordre");
                    ui.add(egui::DragValue::new(&mut m.ordre));
                    ui.end_row();
                    ui.label("Hôte / IP (SSH)");
                    ui.text_edit_singleline(&mut m.hote);
                    ui.end_row();
                    ui.label("Utilisateur SSH");
                    ui.add(egui::TextEdit::singleline(&mut m.ssh_utilisateur).hint_text("par défaut"));
                    ui.end_row();
                    ui.label("Port SSH");
                    ui.add(egui::DragValue::new(&mut m.ssh_port).range(0..=65535));
                    ui.end_row();
                    ui.label("Critique");
                    ui.checkbox(&mut m.critique, "confirmer avant arrêt ou redémarrage");
                    ui.end_row();
                    ui.label("Masquée");
                    ui.checkbox(&mut m.masque, "");
                    ui.end_row();
                });

                ui.separator();
                ui.label(RichText::new("Notes").strong());
                ui.add(
                    egui::TextEdit::multiline(&mut m.notes)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .hint_text("À quoi sert cette machine… (pas de mot de passe)"),
                );

                ui.separator();
                ui.label(RichText::new("Liens de services").strong());
                ui.label(RichText::new("Le premier lien s'ouvre au clic sur la tuile.").weak());
                let mut a_supprimer = None;
                for (i, l) in m.liens.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut l.nom).hint_text("Nom").desired_width(90.0));
                        ui.add(egui::TextEdit::singleline(&mut l.url).hint_text("http://…").desired_width(240.0));
                        if ui.button("🗑").clicked() {
                            a_supprimer = Some(i);
                        }
                    });
                }
                if let Some(i) = a_supprimer {
                    m.liens.remove(i);
                }
                if ui.button("➕ Ajouter un lien").clicked() {
                    m.liens.push(Lien::default());
                }

                ui.separator();
                ui.label(RichText::new("Statistiques du service").strong());
                let w = m.widget.get_or_insert_with(Widget::default);
                egui::Grid::new("widget").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label("Type");
                    egui::ComboBox::from_id_salt("type_widget")
                        .selected_text(if w.genre.is_empty() { "aucun" } else { &w.genre })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut w.genre, String::new(), "aucun");
                            for t in TYPES_WIDGET {
                                ui.selectable_value(&mut w.genre, t.to_string(), t);
                            }
                        });
                    ui.end_row();
                    if !w.genre.is_empty() {
                        ui.label("URL du service");
                        ui.add(egui::TextEdit::singleline(&mut w.url).hint_text("http://192.168.1.x:port"));
                        ui.end_row();
                        ui.label(if w.genre == "immich" { "Clé API (admin)" } else { "Mot de passe d'application" });
                        ui.add(egui::TextEdit::singleline(&mut ed.secret_widget).password(true).hint_text("vide = garder l'actuel"));
                        ui.end_row();
                    }
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Enregistrer").clicked() {
                        enregistrer = true;
                    }
                    if ui.button("Annuler").clicked() {
                        fermer = true;
                    }
                });
            });
        if enregistrer {
            if let Some(Edition {
                mut machine,
                secret_widget,
            }) = self.edition.take()
            {
                if machine.widget.as_ref().is_some_and(|w| w.genre.is_empty()) {
                    machine.widget = None;
                }
                if !secret_widget.is_empty() {
                    let r = secret::enregistrer_widget(machine.vmid, &secret_widget);
                    self.resultat(r);
                }
                let vmid = machine.vmid;
                *self.cfg.machine_mut(vmid) = machine;
                self.enregistrer_config();
                self.reconfigurer();
            }
        } else if fermer {
            self.edition = None;
        }
    }

    /// Catalogue : les paquets du dossier des plugins, prêts à être ajoutés.
    fn fenetre_catalogue(&mut self, ctx: &egui::Context) {
        if !self.catalogue {
            return;
        }
        let dossier = paquets::dossier(&self.cfg.serveur.dossier_plugins);
        let mut ajouter: Option<paquets::Manifeste> = None;
        let (mut fermer, mut manuel, mut actualiser) = (false, false, false);
        let accent = self.accent();
        egui::Window::new("Ajouter un plugin")
            .vscroll(true)
            .max_height(ctx.content_rect().height() - 120.0)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(cadre_fenetre(ctx))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                ui.set_min_width(600.0);
                ui.label(RichText::new(format!("Dossier : {}", dossier.display())).weak().size(11.5));
                ui.add_space(4.0);
                if self.paquets.is_empty() {
                    ui.label(RichText::new("Aucun plugin trouvé. Un plugin est un dossier avec un fichier plugin.json (voir plugins\\README.md).").color(TEXTE_DOUX));
                }
                for paquet in &self.paquets {
                    egui::Frame::new()
                        .fill(Color32::from_white_alpha(6))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            match &paquet.manifeste {
                                Ok(m) => {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(format!("{}  ", m.nom)).strong().size(14.0).color(TEXTE));
                                            if !m.description.is_empty() {
                                                ui.label(RichText::new(&m.description).color(TEXTE_DOUX));
                                            }
                                            let mut infos = vec![m.genre.clone()];
                                            if !m.version.is_empty() {
                                                infos.push(format!("v{}", m.version));
                                            }
                                            if !m.auteur.is_empty() {
                                                infos.push(format!("par {}", m.auteur));
                                            }
                                            if !m.parametres.is_empty() {
                                                infos.push(format!("{} paramètre(s)", m.parametres.len()));
                                            }
                                            ui.label(RichText::new(infos.join("  ·  ")).weak().size(11.0));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let b = egui::Button::new(RichText::new("Ajouter").color(Color32::WHITE)).fill(accent);
                                            if ui.add(b).clicked() {
                                                ajouter = Some(m.clone());
                                            }
                                            let n = self.cfg.plugins.iter().filter(|p| p.paquet == m.id).count();
                                            if n > 0 {
                                                ui.label(RichText::new(format!("déjà ajouté ×{n}")).weak().size(11.0));
                                            }
                                        });
                                    });
                                }
                                Err(e) => {
                                    ui.label(RichText::new(paquet.id()).strong().color(TEXTE));
                                    ui.label(RichText::new(format!("⚠ {e}")).color(ORANGE).size(12.0));
                                }
                            }
                        });
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("📂 Ouvrir le dossier").clicked() {
                        let _ = std::fs::create_dir_all(&dossier);
                        let _ = actions::ouvrir_lien(&dossier.display().to_string());
                    }
                    if ui.button("⟳ Actualiser").clicked() {
                        actualiser = true;
                    }
                    if ui.button("Plugin manuel (commande / URL)…").clicked() {
                        manuel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Fermer").clicked() {
                            fermer = true;
                        }
                    });
                });
            });
        if actualiser {
            self.paquets = paquets::scanner(&dossier);
        }
        if let Some(m) = ajouter {
            let plugin = Plugin {
                id: 0,
                nom: m.nom.clone(),
                icone: m.icone.clone(),
                intervalle_s: m.intervalle_s,
                paquet: m.id.clone(),
                parametres: m
                    .parametres
                    .iter()
                    .filter(|p| !p.est_secret())
                    .map(|p| (p.cle.clone(), p.valeur_defaut()))
                    .collect(),
                ..Default::default()
            };
            self.catalogue = false;
            self.edition_plugin = Some(EditionPlugin::new(plugin));
        } else if manuel {
            self.catalogue = false;
            self.edition_plugin = Some(EditionPlugin::new(Plugin {
                id: 0,
                ..Default::default()
            }));
        } else if fermer {
            self.catalogue = false;
        }
    }

    fn fenetre_plugin(&mut self, ctx: &egui::Context) {
        let Some(ed) = &mut self.edition_plugin else {
            return;
        };
        let manifeste = self
            .paquets
            .iter()
            .find(|q| !ed.plugin.paquet.is_empty() && q.id() == ed.plugin.paquet)
            .and_then(|q| q.manifeste.as_ref().ok().cloned());
        let (mut fermer, mut enregistrer, mut supprimer) = (false, false, false);
        let p = &mut ed.plugin;
        let nouveau = p.id == 0;
        egui::Window::new(if nouveau { format!("Nouveau plugin : {}", p.nom) } else { format!("Plugin : {}", p.nom) })
            .vscroll(true)
            .max_height(ctx.content_rect().height() - 120.0)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(cadre_fenetre(ctx))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                ui.set_min_width(560.0);
                if let Some(m) = &manifeste {
                    if !m.description.is_empty() {
                        ui.label(RichText::new(&m.description).color(TEXTE_DOUX));
                    }
                } else if !p.paquet.is_empty() {
                    ui.label(RichText::new(format!("⚠ Paquet « {} » introuvable dans le dossier des plugins.", p.paquet)).color(ORANGE));
                }
                egui::Grid::new("plugin").num_columns(2).min_col_width(140.0).spacing([16.0, 10.0]).show(ui, |ui| {
                    ui.label("Nom");
                    ui.add(egui::TextEdit::singleline(&mut p.nom).desired_width(380.0));
                    ui.end_row();
                    ui.label("Icône");
                    champ_fichier(ui, &mut p.icone, "nom d'icône, URL ou fichier", &[("Images", &["png", "jpg", "jpeg", "webp"])]);
                    ui.end_row();
                    ui.label("Groupe");
                    ui.add(egui::TextEdit::singleline(&mut p.groupe).desired_width(380.0));
                    ui.end_row();
                    ui.label("Intervalle (s)");
                    ui.add(egui::DragValue::new(&mut p.intervalle_s).range(5..=3600));
                    ui.end_row();
                    if p.paquet.is_empty() {
                        ui.label("Source");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut p.source, "commande".to_string(), "Commande / script");
                            ui.radio_value(&mut p.source, "url".to_string(), "URL (JSON)");
                        });
                        ui.end_row();
                        if p.source == "url" {
                            ui.label("URL");
                            ui.add(egui::TextEdit::singleline(&mut p.url).desired_width(380.0).hint_text("http://192.168.1.x/status.json"));
                        } else {
                            ui.label("Commande");
                            ui.add(
                                egui::TextEdit::multiline(&mut p.commande)
                                    .desired_width(380.0)
                                    .desired_rows(2)
                                    .font(egui::TextStyle::Monospace)
                                    .hint_text("powershell -NoProfile -ExecutionPolicy Bypass -File C:\\plugins\\mon-plugin.ps1"),
                            );
                        }
                        ui.end_row();
                    }
                });

                // Paramètres déclarés par le manifeste
                if let Some(m) = manifeste.as_ref().filter(|m| !m.parametres.is_empty()) {
                    ui.separator();
                    ui.label(RichText::new("Paramètres").strong());
                    egui::Grid::new("parametres").num_columns(2).min_col_width(140.0).spacing([16.0, 10.0]).show(ui, |ui| {
                        for par in &m.parametres {
                            let libelle = if par.requis { format!("{} *", par.libelle()) } else { par.libelle().to_string() };
                            let rep_lib = ui.label(libelle);
                            if !par.aide.is_empty() {
                                rep_lib.on_hover_text(&par.aide);
                            }
                            match par.genre.as_str() {
                                "secret" => {
                                    let deja = p.id != 0 && secret::lire_plugin(p.id, &par.cle).is_some_and(|v| !v.is_empty());
                                    let saisie = ed.secrets.entry(par.cle.clone()).or_default();
                                    ui.add(
                                        egui::TextEdit::singleline(saisie)
                                            .password(true)
                                            .desired_width(380.0)
                                            .hint_text(if deja { "vide = garder l'actuel" } else { "à renseigner" }),
                                    );
                                }
                                "case" => {
                                    let v = p.parametres.entry(par.cle.clone()).or_insert_with(|| par.valeur_defaut());
                                    let mut coche = v == "true";
                                    if ui.checkbox(&mut coche, &par.aide).changed() {
                                        *v = coche.to_string();
                                    }
                                }
                                genre => {
                                    let v = p.parametres.entry(par.cle.clone()).or_insert_with(|| par.valeur_defaut());
                                    ui.add(egui::TextEdit::singleline(v).desired_width(if genre == "nombre" { 120.0 } else { 380.0 }).hint_text(&par.aide));
                                    if genre == "nombre" && !v.trim().is_empty() && v.trim().replace(',', ".").parse::<f64>().is_err() {
                                        ui.end_row();
                                        ui.label("");
                                        ui.label(RichText::new("⚠ nombre attendu").color(ORANGE).size(11.5));
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });
                    ui.label(RichText::new("Les secrets sont rangés dans le Gestionnaire d'identification Windows.").weak().size(11.5));
                } else if p.paquet.is_empty() {
                    ui.label(
                        RichText::new("La source doit renvoyer du JSON (titre, badge, elements : cercle, barre, ligne, cases, texte). Voir plugins\\README.md.")
                            .weak()
                            .size(11.5),
                    );
                    if p.source != "url" {
                        ui.label(RichText::new("⚠ La commande s'exécute sur ce PC avec tes droits : n'y mets que tes propres scripts.").color(ORANGE).size(11.5));
                    }
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Enregistrer").clicked() {
                        enregistrer = true;
                    }
                    if ui.button("Annuler").clicked() {
                        fermer = true;
                    }
                    if !nouveau {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let texte = if ed.confirmer { "Confirmer la suppression" } else { "🗑 Supprimer" };
                            if ui.button(RichText::new(texte).color(ORANGE)).clicked() {
                                if ed.confirmer {
                                    supprimer = true;
                                } else {
                                    ed.confirmer = true;
                                }
                            }
                        });
                    }
                });
            });
        if enregistrer {
            if let Some(EditionPlugin {
                plugin: mut p,
                secrets,
                ..
            }) = self.edition_plugin.take()
            {
                if p.id == 0 {
                    p.id = self.cfg.nouvel_id_plugin();
                    self.cfg.plugins.push(p.clone());
                } else if let Some(existant) = self.cfg.plugins.iter_mut().find(|x| x.id == p.id) {
                    *existant = p.clone();
                }
                for (cle, valeur) in secrets {
                    if !valeur.is_empty() {
                        let r = secret::enregistrer_plugin(p.id, &cle, &valeur);
                        self.resultat(r);
                    }
                }
                self.enregistrer_config();
                self.reconfigurer();
            }
        } else if supprimer {
            if let Some(EditionPlugin { plugin: p, .. }) = self.edition_plugin.take() {
                self.cfg.plugins.retain(|x| x.id != p.id);
                self.contenus.remove(&p.id);
                self.enregistrer_config();
                self.reconfigurer();
                self.message(format!("Plugin « {} » supprimé", p.nom));
            }
        } else if fermer {
            self.edition_plugin = None;
        }
    }

    /// Page Réglages : remplace le tableau de bord, avec le défilement de l'appli.
    fn page_reglages(&mut self, ui: &mut egui::Ui) {
        let accent = self.accent();
        let Some((s, secret_saisi)) = &mut self.reglages else {
            return;
        };
        let (mut fermer, mut enregistrer) = (false, false);
        let (mut exporter, mut importer) = (false, false);
        colonne_centree(ui, 820.0, |ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            // Barre du haut : retour, titre, boutons
            ui.horizontal(|ui| {
                if bouton_discret(ui, "←", "Retour sans enregistrer").clicked() {
                    fermer = true;
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Réglages").size(22.0).color(TEXTE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    boutons_enregistrer(ui, accent, &mut enregistrer, &mut fermer);
                });
            });
            ui.add_space(10.0);

            carte_reglages(ui, "Apparence", |ui| {
                egui::Grid::new("apparence")
                    .num_columns(2)
                    .min_col_width(170.0)
                    .spacing([16.0, 10.0])
                    .show(ui, |ui| {
                        ui.label("Titre");
                        ui.add(
                            egui::TextEdit::singleline(&mut s.titre)
                                .desired_width(360.0)
                                .hint_text("Proxboard"),
                        );
                        ui.end_row();
                        ui.label("Logo");
                        champ_fichier(
                            ui,
                            &mut s.logo,
                            "logo.png, URL ou nom d'icône",
                            &[("Images", &["png", "jpg", "jpeg", "webp"])],
                        );
                        ui.end_row();
                        ui.label("Image de fond");
                        champ_fichier(
                            ui,
                            &mut s.fond_image,
                            "vide = dégradé",
                            &[("Images", &["png", "jpg", "jpeg", "webp"])],
                        );
                        ui.end_row();
                        ui.label("Flou du fond");
                        ui.add(egui::Slider::new(&mut s.fond_flou, 0.0..=40.0).step_by(0.5));
                        ui.end_row();
                        ui.label("Assombrissement du fond");
                        ui.add(egui::Slider::new(&mut s.fond_assombrissement, 0..=220));
                        ui.end_row();
                        ui.label("Couleur d'accent");
                        ui.horizontal(|ui| {
                            ui.color_edit_button_srgb(&mut s.couleur_accent);
                            ui.label(
                                RichText::new("barres, cercles et graphiques")
                                    .weak()
                                    .size(11.5),
                            );
                        });
                        ui.end_row();
                        ui.label("Opacité des menus");
                        ui.add(egui::Slider::new(&mut s.opacite_menus, 60..=255))
                            .on_hover_text("Menu du clic droit et fenêtres");
                        ui.end_row();
                    });
                ui.label(
                    RichText::new(
                        "Le logo s'applique à l'icône de la fenêtre au prochain lancement.",
                    )
                    .weak()
                    .size(11.5),
                );
            });
            carte_reglages(ui, "Connexion à Proxmox", |ui| {
                egui::Grid::new("connexion")
                    .num_columns(2)
                    .min_col_width(170.0)
                    .spacing([16.0, 10.0])
                    .show(ui, |ui| {
                        ui.label("URL Proxmox");
                        ui.add(egui::TextEdit::singleline(&mut s.url).desired_width(360.0));
                        ui.end_row();
                        ui.label("Nœud");
                        ui.add(egui::TextEdit::singleline(&mut s.noeud).desired_width(360.0));
                        ui.end_row();
                        ui.label("ID du jeton");
                        ui.add(egui::TextEdit::singleline(&mut s.jeton_id).desired_width(360.0));
                        ui.end_row();
                        ui.label("Secret du jeton");
                        ui.add(
                            egui::TextEdit::singleline(secret_saisi)
                                .password(true)
                                .desired_width(360.0)
                                .hint_text("vide = garder l'actuel"),
                        );
                        ui.end_row();
                        ui.label("Certificat CA");
                        champ_fichier(
                            ui,
                            &mut s.certificat_ca,
                            "pve-root-ca.pem",
                            &[("Certificats", &["pem", "crt", "cer"])],
                        );
                        ui.end_row();
                        ui.label("Rafraîchissement (s)");
                        ui.add(egui::DragValue::new(&mut s.rafraichissement_s).range(2..=300));
                        ui.end_row();
                    });
            });
            carte_reglages(ui, "Serveur (réveil)", |ui| {
                egui::Grid::new("wol")
                    .num_columns(2)
                    .min_col_width(170.0)
                    .spacing([16.0, 10.0])
                    .show(ui, |ui| {
                        ui.label("Adresse MAC du nœud");
                        let rep = ui.add(
                            egui::TextEdit::singleline(&mut s.mac_wol)
                                .desired_width(200.0)
                                .hint_text("AA:BB:CC:DD:EE:FF"),
                        );
                        if !s.mac_wol.trim().is_empty() && wol::lire_mac(&s.mac_wol).is_err() {
                            rep.on_hover_text("Format attendu : AA:BB:CC:DD:EE:FF");
                            ui.end_row();
                            ui.label("");
                            ui.label(
                                RichText::new("⚠ Adresse MAC invalide")
                                    .color(ORANGE)
                                    .size(11.5),
                            );
                        }
                        ui.end_row();
                        ui.label("Adresse de diffusion");
                        ui.add(
                            egui::TextEdit::singleline(&mut s.broadcast_wol)
                                .desired_width(200.0)
                                .hint_text("255.255.255.255"),
                        );
                        ui.end_row();
                    });
                ui.label(RichText::new("Sur le nœud : ip link show (adresse « link/ether » de la carte reliée au réseau).").weak().size(11.5));
            });
            carte_reglages(ui, "Garde-fou mémoire", |ui| {
                egui::Grid::new("garde")
                    .num_columns(2)
                    .min_col_width(170.0)
                    .spacing([16.0, 10.0])
                    .show(ui, |ui| {
                        ui.label("Vérifier avant démarrage");
                        ui.checkbox(
                            &mut s.garde_memoire,
                            "RAM utilisée + RAM de la machine > RAM physique",
                        );
                        ui.end_row();
                        ui.label("Si la mémoire manque");
                        ui.add_enabled_ui(s.garde_memoire, |ui| {
                            ui.horizontal(|ui| {
                                let mut avertir = !s.garde_bloquer;
                                if ui.checkbox(&mut avertir, "Avertir").changed() {
                                    s.garde_bloquer = !avertir;
                                }
                                let mut bloquer = s.garde_bloquer;
                                if ui.checkbox(&mut bloquer, "Bloquer").changed() {
                                    s.garde_bloquer = bloquer;
                                }
                            });
                        });
                        ui.end_row();
                    });
            });
            carte_reglages(ui, "Services", |ui| {
                egui::Grid::new("services")
                    .num_columns(2)
                    .min_col_width(170.0)
                    .spacing([16.0, 10.0])
                    .show(ui, |ui| {
                        ui.label("Dossier des plugins");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut s.dossier_plugins)
                                    .desired_width(270.0)
                                    .hint_text(paquets::dossier("").display().to_string()),
                            );
                            if ui.button("Parcourir…").clicked()
                                && let Some(d) = rfd::FileDialog::new().pick_folder()
                            {
                                s.dossier_plugins = d.display().to_string();
                            }
                        });
                        ui.end_row();
                        ui.label("Temps de réponse");
                        ui.checkbox(
                            &mut s.latence_services,
                            "mesurer le premier lien de chaque machine (toutes les 30 s)",
                        );
                        ui.end_row();
                    });
            });
            carte_reglages(ui, "SSH", |ui| {
                egui::Grid::new("ssh")
                    .num_columns(2)
                    .min_col_width(170.0)
                    .spacing([16.0, 10.0])
                    .show(ui, |ui| {
                        ui.label("Utilisateur par défaut");
                        ui.add(
                            egui::TextEdit::singleline(&mut s.ssh_utilisateur_defaut)
                                .desired_width(360.0),
                        );
                        ui.end_row();
                    });
            });
            carte_reglages(ui, "Configuration", |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button("⬆ Exporter…")
                        .on_hover_text("Fichier .json sans aucun secret")
                        .clicked()
                    {
                        exporter = true;
                    }
                    if ui.button("⬇ Importer…").clicked() {
                        importer = true;
                    }
                });
                ui.label(RichText::new("L'export contient les réglages, les tuiles et les plugins, jamais les secrets ni les images.").weak().size(11.5));
            });

            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Les secrets sont stockés dans le Gestionnaire d'identification Windows.",
                )
                .weak()
                .size(11.5),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                boutons_enregistrer(ui, accent, &mut enregistrer, &mut fermer);
            });
            ui.add_space(20.0);
        });
        if exporter
            && let Some(chemin) = rfd::FileDialog::new()
                .add_filter("Configuration", &["json"])
                .set_file_name("proxboard.json")
                .save_file()
        {
            let r = self.cfg.exporter(&chemin);
            if r.is_ok() {
                self.message(format!("Configuration exportée : {}", chemin.display()));
            }
            self.resultat(r);
        }
        if importer
            && let Some(chemin) = rfd::FileDialog::new()
                .add_filter("Configuration", &["json"])
                .pick_file()
        {
            match Config::importer(&chemin) {
                Ok(c) => {
                    self.confirmation = Some(Confirmation {
                            titre: "Importer la configuration".into(),
                            lignes: vec![
                                (format!("Remplacer la configuration actuelle par « {} » ?", chemin.display()), TEXTE),
                                (format!("{} machine(s) réglée(s), {} plugin(s).", c.machines.len(), c.plugins.len()), TEXTE_DOUX),
                                ("L'actuelle sera gardée dans config.toml.bak. Les secrets ne changent pas.".into(), TEXTE_DOUX),
                            ],
                            cible: Cible::Import(Box::new(c)),
                            bloque: false,
                            libelle_ok: "Importer".into(),
                        });
                }
                Err(e) => self.erreur = Some(e),
            }
        }
        if enregistrer {
            if let Some((s, secret_saisi)) = self.reglages.take() {
                if !secret_saisi.is_empty() {
                    let r = secret::enregistrer(&s.jeton_id, &secret_saisi);
                    self.resultat(r);
                }
                let titre = s.titre.clone();
                self.cfg.serveur = s;
                self.enregistrer_config();
                self.erreur = None;
                self.reconfigurer();
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Title(if titre.is_empty() {
                        "Proxboard".into()
                    } else {
                        titre
                    }));
                self.message("Réglages enregistrés");
            }
        } else if fermer {
            self.reglages = None;
        }
    }

    fn barre_etat(&self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        if let Some(e) = &self.erreur {
            ui.label(RichText::new(format!("⚠ {e}")).color(ORANGE));
        } else if let Some((m, _)) = self.messages.last() {
            ui.label(RichText::new(m).color(TEXTE_DOUX));
        } else if let Some(t) = self.derniere_maj {
            ui.label(
                RichText::new(format!("Mis à jour il y a {} s", t.elapsed().as_secs()))
                    .color(TEXTE_FAIBLE)
                    .size(11.0),
            );
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.lire_evenements();
        self.zones.clear();
        let opacite = self.apparence().opacite_menus;
        if opacite != self.opacite_appliquee {
            appliquer_style(ui.ctx(), opacite);
            self.opacite_appliquee = opacite;
        }
        self.dessiner_fond(ui);

        let ctx = ui.ctx().clone();

        // Un défilement par page : les Réglages s'ouvrent en haut, et le
        // tableau de bord retrouve sa position au retour.
        let page = if self.reglages.is_some() {
            "page_reglages"
        } else {
            "page_tableau"
        };
        egui::ScrollArea::vertical()
            .id_salt(page)
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 28,
                        right: 28,
                        top: 18,
                        bottom: 18,
                    })
                    .show(ui, |ui| {
                        colonne_centree(ui, LARGEUR_MAX, |ui| {
                            if self.reglages.is_some() {
                                self.page_reglages(ui);
                                return;
                            }
                            self.entete(ui);
                            ui.add_space(14.0);
                            if self.injoignable {
                                self.ecran_eteint(ui);
                                self.sections(ui);
                            } else {
                                self.bandeau(ui);
                                self.sections(ui);
                            }
                            self.barre_etat(ui);
                        });
                    });
            });

        self.fenetre_confirmation(&ctx);
        self.fenetre_machine(&ctx);
        self.fenetre_catalogue(&ctx);
        self.fenetre_plugin(&ctx);
        self.fenetre_equipement(&ctx);
        self.mettre_a_jour_suivis();
        self.fin_glisser(&ctx);

        ctx.request_repaint_after(Duration::from_secs(1));
    }
}

// ================= Utilitaires =================

fn appliquer_style(ctx: &egui::Context, opacite: u8) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.all_styles_mut(|style| {
        style.visuals.window_fill = Color32::from_rgba_unmultiplied(24, 28, 38, opacite);
        style.spacing.menu_margin = egui::Margin::same(8);
        style.visuals.panel_fill = Color32::TRANSPARENT;
        style.visuals.window_corner_radius = CornerRadius::same(8);
        style.visuals.menu_corner_radius = CornerRadius::same(6);
        style.spacing.button_padding = vec2(8.0, 4.0);
    });
}

/// Bouton rond discret (en-tête).
fn bouton_discret(ui: &mut egui::Ui, texte: &str, aide: &str) -> egui::Response {
    let rond = texte.chars().count() <= 2;
    let mut b = egui::Button::new(RichText::new(texte).size(15.0).color(TEXTE_DOUX))
        .fill(Color32::from_rgba_unmultiplied(20, 24, 32, 170))
        .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(22)))
        .corner_radius(CornerRadius::same(if rond { 17 } else { ARRONDI }));
    if rond {
        b = b.min_size(vec2(34.0, 34.0));
    }
    ui.add(b).on_hover_text(aide)
}

/// Badge en haut à droite d'une tuile ; renvoie sa zone.
fn dessiner_badge(painter: &egui::Painter, tuile: Rect, etiquette: &str, couleur: Color32) -> Rect {
    dessiner_badge_a(
        painter,
        tuile.right() - 8.0,
        tuile.top() + 6.0,
        etiquette,
        couleur,
    )
}

/// Badge dont le bord droit est en `droite`.
fn dessiner_badge_a(
    painter: &egui::Painter,
    droite: f32,
    haut: f32,
    etiquette: &str,
    couleur: Color32,
) -> Rect {
    if etiquette.is_empty() {
        return Rect::NOTHING;
    }
    let gal = painter.layout_no_wrap(etiquette.to_string(), FontId::proportional(9.5), couleur);
    let badge = Rect::from_min_size(
        pos2(droite - gal.size().x - 10.0, haut),
        gal.size() + vec2(10.0, 4.0),
    );
    painter.rect_filled(badge, CornerRadius::same(4), couleur.gamma_multiply(0.16));
    painter.rect_stroke(
        badge,
        CornerRadius::same(4),
        egui::Stroke::new(1.0, couleur.gamma_multiply(0.45)),
        egui::StrokeKind::Inside,
    );
    painter.galley(badge.min + vec2(5.0, 2.0), gal, couleur);
    badge
}

/// Petit chevron ⌄ / ⌃ dessiné au trait.
fn chevron(painter: &egui::Painter, centre: egui::Pos2, haut: bool, couleur: Color32) {
    let (dx, dy) = (5.0, if haut { -3.0 } else { 3.0 });
    let trait_ = egui::Stroke::new(1.8, couleur);
    painter.line_segment([centre + vec2(-dx, -dy), centre + vec2(0.0, dy)], trait_);
    painter.line_segment([centre + vec2(0.0, dy), centre + vec2(dx, -dy)], trait_);
}

/// Actions communes du menu clic droit d'une machine.
fn menu_actions(ui: &mut egui::Ui, actif: bool, m: &Machine, demande: &mut Option<Demande>) {
    if actif {
        if ui.button("⏹  Arrêter").clicked() {
            *demande = Some(Demande::Alimentation(Action::Arreter));
        }
        if ui.button("↻  Redémarrer").clicked() {
            *demande = Some(Demande::Alimentation(Action::Redemarrer));
        }
    } else if ui.button("▶  Démarrer").clicked() {
        *demande = Some(Demande::Alimentation(Action::Demarrer));
    }
    ui.separator();
    for l in &m.liens {
        let titre = if l.nom.is_empty() {
            l.url.clone()
        } else {
            l.nom.clone()
        };
        if ui.button(format!("🔗  {titre}")).clicked() {
            *demande = Some(Demande::Lien(l.url.clone()));
        }
    }
    if ui.button("⌨  SSH").clicked() {
        *demande = Some(Demande::Ssh);
    }
    if ui.button("🖥  Console noVNC").clicked() {
        *demande = Some(Demande::Console);
    }
}

/// Rangée de trois barres (libellé, pourcentage, barre), comme la capture.
fn rangee_barres(
    painter: &egui::Painter,
    tuile: Rect,
    y: f32,
    barres: &[(&str, Option<f32>, String)],
    accent: Color32,
) {
    let n = barres.len() as f32;
    let (marge, ecart) = (12.0, 14.0);
    let lc = (tuile.width() - 2.0 * marge - ecart * (n - 1.0)) / n;
    for (i, (libelle, f, valeur)) in barres.iter().enumerate() {
        let x = tuile.left() + marge + i as f32 * (lc + ecart);
        texte(
            painter,
            pos2(x, y + 2.0),
            Align2::LEFT_TOP,
            libelle,
            12.0,
            TEXTE_DOUX,
            lc,
        );
        let lv = 46.0_f32.min(lc * 0.45);
        texte(
            painter,
            pos2(x, y + 21.0),
            Align2::LEFT_TOP,
            valeur,
            12.0,
            TEXTE,
            if f.is_some() { lv } else { lc },
        );
        if let Some(f) = f {
            barre(
                painter,
                Rect::from_min_size(pos2(x + lv + 4.0, y + 25.0), vec2(lc - lv - 4.0, 8.0)),
                *f,
                accent,
            );
        }
    }
}

fn fraction(utilise: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (utilise as f64 / total as f64) as f32
    }
}

/// Hauteur approximative des notes (8 lignes au plus).
fn hauteur_notes(notes: &str, largeur: f32) -> f32 {
    if notes.trim().is_empty() {
        return 0.0;
    }
    let par_ligne = ((largeur - 24.0) / 6.8).max(10.0);
    let lignes: f32 = notes
        .lines()
        .map(|l| (l.chars().count() as f32 / par_ligne).ceil().max(1.0))
        .sum();
    18.0 + lignes.min(8.0) * 17.0 + 6.0
}

/// Nom lisible du type de système Proxmox (`ostype`).
fn nom_systeme(ostype: &str) -> String {
    match ostype {
        "l26" | "l24" => "Linux".into(),
        "win11" => "Windows 11 / Server 2022+".into(),
        "win10" => "Windows 10 / Server 2016-2019".into(),
        "win8" => "Windows 8 / Server 2012".into(),
        "win7" | "w2k8" | "wxp" | "w2k" | "w2k3" | "wvista" => "Windows (ancien)".into(),
        "other" => "Autre".into(),
        "" => String::new(),
        autre => {
            let mut c = autre.chars();
            c.next()
                .map(|p| p.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        }
    }
}

fn titre_section(ui: &mut egui::Ui, titre: &str) {
    ui.add_space(6.0);
    ui.label(
        RichText::new(titre.to_uppercase())
            .size(12.0)
            .color(TEXTE_DOUX),
    );
    ui.add_space(4.0);
}

/// Rangée de cases (valeur au-dessus, libellé en dessous), comme Homepage.
fn rangee_cases(painter: &egui::Painter, tuile: Rect, y: f32, cases: &[(String, String)]) {
    if cases.is_empty() {
        return;
    }
    let n = cases.len() as f32;
    let (marge, ecart) = (8.0, 6.0);
    let lc = (tuile.width() - 2.0 * marge - ecart * (n - 1.0)) / n;
    for (i, (valeur, libelle)) in cases.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(tuile.left() + marge + i as f32 * (lc + ecart), y),
            vec2(lc, H_RANGEE_STATS - 6.0),
        );
        painter.rect_filled(r, CornerRadius::same(4), fond_case());
        texte(
            painter,
            pos2(r.center().x, r.top() + 5.0),
            Align2::CENTER_TOP,
            valeur,
            12.5,
            TEXTE_DOUX,
            lc - 8.0,
        );
        texte(
            painter,
            pos2(r.center().x, r.top() + 21.0),
            Align2::CENTER_TOP,
            libelle,
            11.0,
            TEXTE,
            lc - 8.0,
        );
    }
}

fn duree(s: u64) -> String {
    let (j, h, m) = (s / 86_400, (s % 86_400) / 3_600, (s % 3_600) / 60);
    if j > 0 {
        format!("{j} j {h} h")
    } else {
        format!("{h} h {m} min")
    }
}

fn cadre_fenetre(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(18))
}

/// Champ texte + bouton « Parcourir… » qui ouvre le sélecteur de fichiers Windows.
fn champ_fichier(
    ui: &mut egui::Ui,
    valeur: &mut String,
    indice: &str,
    filtres: &[(&str, &[&str])],
) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(valeur)
                .desired_width(270.0)
                .hint_text(indice),
        );
        if ui.button("Parcourir…").clicked() {
            let mut dialogue = rfd::FileDialog::new();
            for (nom, ext) in filtres {
                dialogue = dialogue.add_filter(*nom, ext);
            }
            if let Some(dossier) = std::path::Path::new(valeur.trim())
                .parent()
                .filter(|d| d.is_dir())
            {
                dialogue = dialogue.set_directory(dossier);
            }
            if let Some(chemin) = dialogue.pick_file() {
                *valeur = chemin.display().to_string();
            }
        }
    });
}

/// Colonne centrée d'au plus `largeur_max` pixels.
fn colonne_centree(ui: &mut egui::Ui, largeur_max: f32, contenu: impl FnOnce(&mut egui::Ui)) {
    let dispo = ui.available_width();
    let largeur = dispo.min(largeur_max);
    ui.horizontal_top(|ui| {
        ui.add_space(((dispo - largeur) / 2.0).max(0.0));
        ui.vertical(|ui| {
            ui.set_width(largeur);
            contenu(ui);
        });
    });
}

/// Une section de la page Réglages, dans une carte translucide.
fn carte_reglages(ui: &mut egui::Ui, titre: &str, contenu: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(fond_tuile(false))
        .stroke(bord())
        .corner_radius(CornerRadius::same(ARRONDI))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(titre).strong().size(14.0).color(TEXTE));
            ui.add_space(6.0);
            contenu(ui);
        });
    ui.add_space(ECART);
}

fn boutons_enregistrer(
    ui: &mut egui::Ui,
    accent: Color32,
    enregistrer: &mut bool,
    fermer: &mut bool,
) {
    let principal = egui::Button::new(RichText::new("Enregistrer").color(Color32::WHITE))
        .fill(accent)
        .corner_radius(CornerRadius::same(6))
        .min_size(vec2(110.0, 30.0));
    if ui.add(principal).clicked() {
        *enregistrer = true;
    }
    let secondaire = egui::Button::new("Annuler")
        .corner_radius(CornerRadius::same(6))
        .min_size(vec2(90.0, 30.0));
    if ui.add(secondaire).clicked() {
        *fermer = true;
    }
}
