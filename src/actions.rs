//! Actions locales : ouvrir un lien, la console noVNC ou une session SSH.

use std::process::Command;

pub fn ouvrir_lien(url: &str) -> Result<(), String> {
    open::that(url).map_err(|e| format!("Impossible d'ouvrir {url} : {e}"))
}

/// Ouvre la console noVNC de la machine dans l'interface web de Proxmox.
/// Il faut être connecté à l'interface web dans le navigateur.
pub fn ouvrir_console(
    url_pve: &str,
    noeud: &str,
    genre: &str,
    vmid: u32,
    nom: &str,
) -> Result<(), String> {
    let console = if genre == "lxc" { "lxc" } else { "kvm" };
    let url = format!(
        "{}/?console={console}&novnc=1&vmid={vmid}&vmname={nom}&node={noeud}&resize=off&cmd=",
        url_pve.trim_end_matches('/')
    );
    ouvrir_lien(&url)
}

/// Ouvre une session SSH dans Windows Terminal (ou dans une console classique).
pub fn ouvrir_ssh(utilisateur: &str, hote: &str, port: u16) -> Result<(), String> {
    let cible = if utilisateur.is_empty() {
        hote.to_string()
    } else {
        format!("{utilisateur}@{hote}")
    };
    let port = if port == 0 { 22 } else { port }.to_string();

    #[cfg(windows)]
    {
        if Command::new("wt")
            .args(["ssh", "-p", &port, &cible])
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
        Command::new("cmd")
            .args(["/c", "start", "ssh", "-p", &port, &cible])
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Impossible de lancer SSH : {e}"))
    }
    #[cfg(not(windows))]
    {
        Command::new("x-terminal-emulator")
            .args(["-e", "ssh", "-p", &port, &cible])
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Impossible de lancer SSH : {e}"))
    }
}
