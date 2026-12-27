//! Icônes des tuiles : téléchargées depuis la bibliothèque dashboard-icons
//! (comme Homepage), gardées en cache sur le disque, ou lues depuis un fichier local.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const CDN: &str = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png";

enum Etat {
    EnCours,
    Prete(TextureHandle),
    Echec,
}

pub struct Icones {
    etats: HashMap<String, Etat>,
    tx: Sender<(String, Option<Vec<u8>>)>,
    rx: Receiver<(String, Option<Vec<u8>>)>,
}

impl Icones {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            etats: HashMap::new(),
            tx,
            rx,
        }
    }

    /// Renvoie la texture de l'icône si elle est prête, et lance son
    /// chargement sinon.
    pub fn obtenir(&mut self, ctx: &egui::Context, source: &str) -> Option<TextureHandle> {
        if source.is_empty() {
            return None;
        }
        // Récupère les téléchargements terminés.
        while let Ok((cle, octets)) = self.rx.try_recv() {
            let etat = octets
                .and_then(|o| decoder(&o))
                .map(|img| Etat::Prete(ctx.load_texture(&cle, img, TextureOptions::LINEAR)))
                .unwrap_or(Etat::Echec);
            self.etats.insert(cle, etat);
        }
        match self.etats.get(source) {
            Some(Etat::Prete(t)) => Some(t.clone()),
            Some(_) => None,
            None => {
                self.etats.insert(source.to_string(), Etat::EnCours);
                let (tx, cle, ctx) = (self.tx.clone(), source.to_string(), ctx.clone());
                std::thread::spawn(move || {
                    let octets = charger(&cle);
                    let _ = tx.send((cle, octets));
                    ctx.request_repaint();
                });
                None
            }
        }
    }
}

fn dossier_cache() -> PathBuf {
    directories::ProjectDirs::from("", "", "Proxboard")
        .map(|d| d.cache_dir().join("icones"))
        .unwrap_or_else(|| PathBuf::from("icones"))
}

/// `source` peut être un nom dashboard-icons, une URL ou un chemin local.
fn charger(source: &str) -> Option<Vec<u8>> {
    let est_url = source.starts_with("http://") || source.starts_with("https://");
    let est_fichier =
        !est_url && (source.contains('\\') || source.contains('/') || source.contains(':'));
    if est_fichier {
        return std::fs::read(source).ok();
    }

    let nom_cache: String = source
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let chemin = dossier_cache().join(format!("{nom_cache}.img"));
    if let Ok(o) = std::fs::read(&chemin) {
        return Some(o);
    }

    let url = if est_url {
        source.to_string()
    } else {
        format!("{CDN}/{source}.png")
    };
    let octets = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?
        .get(url)
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .bytes()
        .ok()?
        .to_vec();
    let _ = std::fs::create_dir_all(dossier_cache());
    let _ = std::fs::write(&chemin, &octets);
    Some(octets)
}

pub fn decoder(octets: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(octets).ok()?.to_rgba8();
    let taille = [img.width() as usize, img.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(taille, img.as_raw()))
}

/// Devine un nom d'icône dashboard-icons à partir du nom Proxmox.
pub fn deviner(nom: &str, genre: &str) -> String {
    let n = nom.to_lowercase();
    let table: [(&str, &str); 21] = [
        ("immich", "immich"),
        ("pihole", "pi-hole"),
        ("pi-hole", "pi-hole"),
        ("tailscale", "tailscale"),
        ("syncthing", "syncthing"),
        ("guacamole", "apache-guacamole"),
        ("pfsense", "pfsense"),
        ("nginx", "nginx"),
        ("apache", "apache"),
        ("debian", "debian-linux"),
        ("ubuntu", "ubuntu-linux"),
        ("raspberry", "raspberry-pi"),
        ("synology", "synology"),
        ("imprimante", "printer"),
        ("routeur", "router"),
        ("freebox", "router"),
        ("livebox", "router"),
        ("bbox", "router"),
        ("win", "windows-10"),
        ("wds", "windows-10"),
        ("rodc", "microsoft-active-directory"),
    ];
    for (motif, icone) in table {
        if n.contains(motif) {
            return icone.into();
        }
    }
    if n.contains("srvadds") || (n.contains("ad") && n.starts_with("srv")) {
        return "microsoft-active-directory".into();
    }
    if genre == "lxc" {
        "linux".into()
    } else {
        String::new()
    }
}
