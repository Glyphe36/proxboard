<p align="center"><img src="assets/proxboard.png" width="112" alt="Logo de Proxboard"></p>

# Proxboard

**Tableau de bord natif et léger pour Proxmox VE, sous Windows.**
Une page d'accueil pour ton homelab, dans l'esprit de [Homepage](https://gethomepage.dev), mais en
application native (Rust + egui) : pas de serveur à installer, pas de navigateur ouvert.

![Aperçu de Proxboard](docs/apercu.png)

> *English summary below.*
> Proxboard n'est pas affilié à Proxmox Server Solutions GmbH. « Proxmox » est une marque de son détenteur.

## Fonctionnalités

- **Bandeau** : CPU et RAM du nœud, chaque stockage, débit réseau, en cercles de pourcentage.
- **Tuiles** pour chaque VM et conteneur : barres CPU / RAM / disque, badge d'état, temps de réponse du service.
- **Tuile dépliable** (⌄) : graphiques de la dernière heure, détails (système, IP, cœurs, réseau), actions rapides, notes.
- **Actions** : clic gauche = ouvrir le service (sinon SSH) ; clic droit = démarrer, arrêter, redémarrer, SSH, console noVNC.
- **Garde-fous** : confirmation pour les machines critiques, alerte (ou blocage) si la RAM manque avant un démarrage.
- **Serveur éteint** : écran dédié avec réveil **Wake-on-LAN** ; extinction / redémarrage du nœud.
- **Équipements externes** : Raspberry Pi, NAS, box… affichés à côté des machines Proxmox, avec leur état et leurs mesures ([détails](#équipements-externes)).
- **Widgets de services** : Immich, Pi-hole v6.
- **Plugins** : tuiles personnalisées en PowerShell ou par URL, avec formulaire de paramètres ([format](plugins/README.md)).
- **Personnalisation** : titre, logo, fond d'image avec flou, couleur d'accent, glisser-déposer des tuiles, recherche (Ctrl+F).
- **Sécurité** : jeton API Proxmox dédié aux droits limités ; secrets dans le Gestionnaire d'identification Windows ; vérification TLS conservée (certificat du nœud).
- **Export / import** de la configuration (sans secret).

## Installation

1. Télécharger `Proxboard-Setup-x.y.z.exe` dans les [Releases](../../releases).
2. Lancer l'installeur (pas besoin de droits administrateur : installation dans `%LOCALAPPDATA%\Programs\Proxboard`).

Windows 10 ou 11, 64 bits. Rien d'autre à installer : ni Rust, ni Redistribuable Visual C++ (le runtime est intégré à l'exécutable).

## Préparer Proxmox

### 1. Un jeton API dédié (sur le nœud, en root)

```bash
pveum user add proxboard@pve --comment "Proxboard"
pveum role add ProxboardOps --privs "VM.Audit,VM.PowerMgmt,Sys.Audit,Datastore.Audit"
pveum user token add proxboard@pve app --privsep 1
pveum acl modify / --users proxboard@pve --roles ProxboardOps
pveum acl modify / --tokens 'proxboard@pve!app' --roles ProxboardOps
```

Le secret du jeton ne s'affiche qu'une fois : le coller dans **⚙ Réglages → Secret du jeton**.
Le jeton peut lire l'état et démarrer / arrêter les machines, mais **ni créer ni supprimer**.

Facultatif, pour éteindre ou redémarrer le nœud depuis Proxboard :

```bash
pveum role modify ProxboardOps --privs "Sys.PowerMgmt" --append 1
```

### 2. Le certificat du nœud

Proxmox utilise un certificat auto-signé. Plutôt que de désactiver la vérification TLS, Proxboard
fait confiance au certificat racine du nœud :

```powershell
scp root@<ip-du-noeud>:/etc/pve/pve-root-ca.pem $env:APPDATA\Proxboard\
```

puis **⚙ Réglages → Certificat CA → Parcourir…**

### 3. Réglages

Dans **⚙ Réglages** : URL (`https://<ip-du-noeud>:8006`), nom du nœud (`pve`), ID du jeton
(`proxboard@pve!app`), secret, certificat. Pour le réveil : adresse MAC du nœud (`ip link show`)
et Wake-on-LAN activé dans le BIOS.

## Utilisation

| Action | Comment |
|---|---|
| Ouvrir un service | Clic gauche sur la tuile (premier lien, sinon SSH) |
| Démarrer / arrêter / redémarrer | Clic droit sur la tuile |
| Plus d'informations | Chevron ⌄ de la tuile |
| Régler une tuile (nom, icône, liens, SSH, widget, notes) | Clic droit → Modifier… |
| Réorganiser | ✏ (mode édition), puis glisser-déposer |
| Rechercher | Ctrl+F, Entrée ouvre le premier résultat, Échap efface |
| Rafraîchir | Ctrl+R |
| Éteindre / redémarrer le nœud | Clic droit sur le bloc du nœud |
| Ajouter un équipement externe ou un plugin | ＋ |

Les icônes viennent de la bibliothèque [dashboard-icons](https://github.com/homarr-labs/dashboard-icons)
(nom à indiquer dans Modifier → Icône), d'une URL ou d'un fichier local.

### Équipements externes

Pour afficher un appareil que Proxmox ne gère pas (Raspberry Pi, NAS, box…) :
**＋ → Équipement externe…**, puis son nom et son adresse IP. Rien à installer dessus :
la tuile indique s'il est **en ligne** ou **hors ligne**, et un clic ouvre son premier lien, sinon SSH.
Ces tuiles restent visibles quand le serveur Proxmox est éteint.

Pour voir aussi le processeur, la mémoire, le disque et la température, il faut
[Glances](https://github.com/nicolargo/glances) sur l'appareil. Sur un Raspberry Pi, avec
l'utilisateur habituel (pas root) :

```bash
sudo apt update
sudo apt install -y glances python3-bottle python3-fastapi python3-uvicorn python3-jinja2
sudo tee /etc/systemd/system/glances-web.service >/dev/null <<EOF
[Unit]
Description=Glances pour Proxboard
After=network-online.target
Wants=network-online.target

[Service]
User=$USER
ExecStart=/usr/bin/glances -w --disable-webui -B 0.0.0.0 -p 61208
Restart=always

[Install]
WantedBy=multi-user.target
EOF
sudo systemctl daemon-reload
sudo systemctl enable --now glances-web
```

Puis, dans Proxboard : clic droit sur la tuile → **Modifier…** → cocher
**Afficher processeur, mémoire, disque et température**.

> ⚠ Glances répond sans mot de passe à tout le réseau local (y compris la liste des processus) :
> n'ouvre jamais le port 61208 sur Internet. Pour tout enlever : `sudo systemctl disable --now glances-web`.

### Widgets de services

| Type | URL | Clé |
|---|---|---|
| `immich` | `http://<ip>:2283` | Clé API d'un administrateur |
| `pihole` | `http://<ip>` | Mot de passe d'application (Pi-hole v6) |

## Plugins

Un plugin est un dossier `plugins\<id>\` avec un manifeste `plugin.json` et un script PowerShell
(ou une URL) qui renvoie du JSON : cercles, barres, lignes, cases, texte et badge.
Les paramètres déclarés (IP, clé API…) se remplissent dans l'appli.

→ **[Format complet des plugins](plugins/README.md)** · exemple : [`plugins/etat-pc`](plugins/etat-pc)

> ⚠ Un plugin s'exécute sur le PC avec les droits de l'utilisateur : n'installe que des plugins dont tu as lu le script.

## Configuration

`%APPDATA%\Proxboard\config\config.toml`, créé au premier lancement et modifiable depuis l'appli.
Les secrets (jeton, clés des widgets et des plugins) sont dans le Gestionnaire d'identification
Windows, jamais dans ce fichier. **⚙ Réglages → Configuration** : export / import en `.json`.

## Compiler depuis les sources

Prérequis : [Rust](https://rustup.rs) avec les outils de compilation C++ de Visual Studio.

```powershell
winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
winget install Rustlang.Rustup
```

```powershell
cargo run               # développement
cargo build --release   # target\release\proxboard.exe
```

### Créer l'installeur

```powershell
winget install JRSoftware.InnoSetup
powershell -NoProfile -ExecutionPolicy Bypass -File .\installer\build-installer.ps1
# → dist\Proxboard-Setup-<version>.exe
```

`-ExecutionPolicy Bypass` lève, pour cette commande seulement, le blocage des scripts
PowerShell activé par défaut sous Windows. Pour autoriser durablement tes propres scripts :
`Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`, puis `.\installer\build-installer.ps1`.

La version vient de `Cargo.toml`. L'icône `assets/proxboard.ico` (facultative) est intégrée à
l'exécutable et à l'installeur.

### Organisation du code

| Fichier | Rôle |
|---|---|
| `src/main.rs` | Interface (egui) |
| `src/api.rs` | Client de l'API Proxmox |
| `src/worker.rs` | Thread de fond : rafraîchissement, actions, widgets, plugins, latences |
| `src/config.rs` | Configuration (`config.toml`), export / import |
| `src/secret.rs` | Secrets dans le Gestionnaire d'identification Windows |
| `src/theme.rs` | Couleurs et dessin (barres, anneaux, courbes) |
| `src/equipements.rs` | Équipements externes : état et mesures Glances |
| `src/icones.rs` | Téléchargement et cache des icônes |
| `src/widgets.rs` | Widgets Immich et Pi-hole |
| `src/plugins.rs` | Exécution et rendu des plugins |
| `src/paquets.rs` | Paquets de plugins : manifeste, paramètres, détection |
| `src/wol.rs` | Wake-on-LAN |
| `src/actions.rs` | Liens, console noVNC, SSH |
| `installer/` | Installeur Inno Setup |

## Contribuer

Les contributions sont bienvenues : voir [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

Au choix : [MIT](LICENSE-MIT) ou [Apache 2.0](LICENSE-APACHE).
Toute contribution est publiée sous ces deux licences, sauf mention contraire.

---

## English summary

**Proxboard** is a lightweight native Windows dashboard for Proxmox VE (Rust + egui), inspired by
Homepage: node, storage and network gauges; a tile per VM/container with CPU/RAM/disk bars;
start/stop/reboot, SSH and noVNC console; Wake-on-LAN for a sleeping node; a memory guard
before starting a VM; tiles for devices outside Proxmox (Raspberry Pi, NAS…) with optional Glances metrics;
Immich and Pi-hole widgets; and JSON plugins written in PowerShell or
served over HTTP. The interface is currently in French. Install it from the Releases page, create a
restricted API token (see *Préparer Proxmox* above) and fill in **⚙ Réglages**.
Licensed under MIT or Apache-2.0.
