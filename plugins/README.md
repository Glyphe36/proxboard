# Plugins de Proxboard — format de référence

Un plugin est une **tuile personnalisée**. Il va chercher des données (script PowerShell ou URL)
et renvoie un **JSON** que l'appli dessine dans le style du tableau de bord : cercles, barres,
lignes, cases, texte et badge.

## 1. Structure

Un plugin est un **dossier** dans le dossier des plugins (par défaut `plugins\` du projet ;
réglable dans ⚙ Réglages → Services) :

```text
plugins\
  onduleur-apc\          ← dossier du plugin (même nom que son « id »)
    plugin.json          ← manifeste (obligatoire)
    plugin.ps1           ← script (type « powershell »)
    README.md            ← facultatif : notes sur le plugin
```

L'appli détecte les dossiers toute seule. Pour l'ajouter au tableau de bord :
**＋ → Ajouter**, puis remplir ses paramètres. On peut ajouter le même plugin plusieurs fois
(par exemple deux onduleurs avec des IP différentes).

## 2. Le manifeste `plugin.json`

```json
{
  "id": "onduleur-apc",
  "nom": "Onduleur APC",
  "version": "1.0.0",
  "auteur": "Ton nom",
  "description": "Charge, autonomie et état de l'onduleur.",
  "icone": "apc",
  "type": "powershell",
  "script": "plugin.ps1",
  "intervalle_s": 30,
  "parametres": [
    { "cle": "ip",  "libelle": "Adresse IP", "type": "texte",  "defaut": "192.168.1.50", "requis": true },
    { "cle": "cle_api", "libelle": "Clé API", "type": "secret", "requis": true, "aide": "Paramètres → API" },
    { "cle": "seuil", "libelle": "Seuil d'alerte (%)", "type": "nombre", "defaut": 80 },
    { "cle": "https", "libelle": "HTTPS", "type": "case", "defaut": false, "aide": "Utiliser https://" }
  ]
}
```

| Champ | Obligatoire | Rôle |
|---|---|---|
| `id` | oui | Identifiant unique, en minuscules avec des tirets ; même nom que le dossier |
| `nom` | oui | Nom affiché par défaut sur la tuile |
| `type` | oui | `powershell` ou `url` |
| `script` | type `powershell` | Fichier du script, relatif au dossier du plugin |
| `url` | type `url` | Adresse qui renvoie le JSON ; `{{cle}}` est remplacé par la valeur du paramètre |
| `entetes` | non | En-têtes HTTP (type `url`), ex. `{ "Authorization": "Bearer {{cle_api}}" }` |
| `intervalle_s` | non | Rafraîchissement en secondes (30 par défaut, 5 au minimum) |
| `icone` | non | Nom dashboard-icons (`pi-hole`, `apc`…), URL ou chemin d'image |
| `version`, `auteur`, `description` | non | Affichés dans le catalogue |
| `parametres` | non | Liste des réglages demandés à l'utilisateur (voir ci-dessous) |

### Paramètres

| Champ | Rôle |
|---|---|
| `cle` | Nom technique (lettres, chiffres, `_`) |
| `libelle` | Texte affiché dans le formulaire |
| `type` | `texte`, `nombre`, `case` (`"true"`/`"false"`) ou `secret` |
| `defaut` | Valeur proposée |
| `requis` | Si `true` et vide, la tuile affiche « paramètre à renseigner » |
| `aide` | Info-bulle ou texte d'aide |

Les **secrets** sont rangés dans le Gestionnaire d'identification Windows, jamais dans un fichier.

## 3. Ce que reçoit le script

Le script PowerShell est lancé ainsi, **dans le dossier du plugin** :

```text
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File plugin.ps1
```

Chaque paramètre arrive en **variable d'environnement** `PD_<CLE EN MAJUSCULES>` :
`ip` → `$env:PD_IP`, `cle_api` → `$env:PD_CLE_API`.
Une case cochée vaut `"true"`, un nombre arrive en texte (`[double]$env:PD_SEUIL`).

Règles :
- écrire **un seul objet JSON** sur la sortie standard, rien d'autre (pas de `Write-Host`) ;
- se terminer en moins de **15 secondes** ;
- enregistrer le `.ps1` en **UTF-8 avec BOM** (sinon PowerShell 5 abîme les accents) ;
- commencer par `[Console]::OutputEncoding = [System.Text.Encoding]::UTF8` ;
- en cas d'erreur, renvoyer `{ "erreur": "message" }` : la tuile affiche un badge ERREUR et le message.

## 4. Le JSON renvoyé

```json
{
  "titre": "APC Back-UPS Pro",
  "sous_titre": "Onduleur du bureau",
  "badge": { "texte": "SUR BATTERIE", "couleur": "orange" },
  "elements": [
    { "type": "cercle", "valeur": 64, "max": 100, "texte": "64 %",
      "lignes": [ { "libelle": "Autonomie", "valeur": "14:00" },
                  { "libelle": "Charge", "valeur": "58 %" } ] },
    { "type": "barre", "libelle": "Charge", "valeur": 58, "max": 100, "texte": "58 %", "couleur": "bleu" },
    { "type": "ligne", "libelle": "Entrée", "valeur": "230 V" },
    { "type": "cases", "cases": [ { "valeur": "0 V", "libelle": "ENTRÉE" }, { "valeur": "229 V", "libelle": "SORTIE" } ] },
    { "type": "texte", "texte": "198.51.100.42", "taille": 22 }
  ]
}
```

Tout est facultatif. `titre` et `sous_titre` remplacent le nom de la tuile ; sans eux, la tuile
garde le nom choisi dans l'appli.

| Élément | Champs | Rendu |
|---|---|---|
| `cercle` | `valeur`, `max` (100), `texte`, `couleur`, `lignes` | Anneau de pourcentage, avec des lignes libellé / valeur à sa droite |
| `barre` | `libelle`, `valeur`, `max` (100), `texte`, `couleur` | Libellé, texte à droite, barre en dessous |
| `ligne` | `libelle`, `valeur` | Libellé à gauche, valeur à droite |
| `cases` | `cases` : liste de `{ valeur, libelle }` | Cases côte à côte, comme les stats des services |
| `texte` | `texte`, `taille` (14), `couleur` | Texte libre (une ligne) |

Couleurs : `accent` (couleur des Réglages), `vert`, `orange`, `rouge`, `bleu`, `gris` ou `#RRGGBB`.
`valeur` et `max` sont des **nombres** (pas des textes).

## 5. Exemple de script

Voir `etat-pc\` (processeur, mémoire et disque du PC). Le squelette d'un plugin :

```powershell
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
try {
    $ip = $env:PD_IP
    # … récupérer les données …
    @{
        titre    = "Mon service"
        badge    = @{ texte = "OK"; couleur = "vert" }
        elements = @(
            @{ type = "ligne"; libelle = "Adresse"; valeur = $ip }
        )
    } | ConvertTo-Json -Depth 8 -Compress
}
catch {
    @{ erreur = $_.Exception.Message } | ConvertTo-Json -Compress
}
```

## 6. Tester un plugin

Dans PowerShell, depuis le dossier du plugin :

```powershell
$env:PD_IP = "192.168.1.50"
powershell -NoProfile -ExecutionPolicy Bypass -File .\plugin.ps1
```

La sortie doit être un JSON valide. Dans l'appli : clic droit sur la tuile → **Rafraîchir**.

## 7. Partager un plugin

Un plugin, c'est juste son dossier : pour le partager, il suffit de le zipper ou de proposer une
*pull request* (voir [CONTRIBUTING.md](../CONTRIBUTING.md)). Ajoute un `README.md` qui explique ce
qu'il affiche et ce qu'il faut activer côté service.

> ⚠ Un plugin s'exécute sur le PC avec tes droits : n'installe que des plugins dont tu as lu le script.
