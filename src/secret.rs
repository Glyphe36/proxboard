//! Secret du jeton API, stocké dans le Gestionnaire d'identification
//! Windows (« Informations d'identification Windows »).

const SERVICE: &str = "proxboard";
/// Service utilisé avant le renommage : lu une fois puis recopié.
const ANCIEN_SERVICE: &str = "proxmox-dashboard";

fn entree(jeton_id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, jeton_id).map_err(|e| e.to_string())
}

pub fn lire(jeton_id: &str) -> Option<String> {
    if let Some(v) = entree(jeton_id).ok().and_then(|e| e.get_password().ok()) {
        return Some(v);
    }
    // Migration depuis l'ancien nom de l'appli.
    let ancien = keyring::Entry::new(ANCIEN_SERVICE, jeton_id)
        .ok()?
        .get_password()
        .ok()?;
    let _ = enregistrer(jeton_id, &ancien);
    Some(ancien)
}

pub fn enregistrer(jeton_id: &str, secret: &str) -> Result<(), String> {
    entree(jeton_id)?
        .set_password(secret)
        .map_err(|e| e.to_string())
}

/// Clé (API key ou mot de passe d'application) du widget d'une machine.
fn cle_widget(vmid: u32) -> String {
    format!("widget-{vmid}")
}

pub fn lire_widget(vmid: u32) -> Option<String> {
    lire(&cle_widget(vmid))
}

pub fn enregistrer_widget(vmid: u32, secret: &str) -> Result<(), String> {
    enregistrer(&cle_widget(vmid), secret)
}

/// Secret d'un paramètre de plugin.
fn cle_plugin(id: u32, parametre: &str) -> String {
    format!("plugin-{id}-{parametre}")
}

pub fn lire_plugin(id: u32, parametre: &str) -> Option<String> {
    lire(&cle_plugin(id, parametre))
}

pub fn enregistrer_plugin(id: u32, parametre: &str, secret: &str) -> Result<(), String> {
    enregistrer(&cle_plugin(id, parametre), secret)
}
