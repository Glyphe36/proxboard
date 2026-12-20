# Contribuer à Proxboard

Merci de ton intérêt ! Quelques règles simples :

## Signaler un problème

Ouvre une *issue* avec :
- la version de Proxboard et de Windows, la version de Proxmox VE ;
- ce que tu as fait, ce qui s'est passé et ce que tu attendais ;
- le message affiché en bas de la fenêtre, s'il y en a un.

**Ne colle jamais** de secret de jeton, de mot de passe ou de clé API dans une issue.

## Proposer une modification

1. Crée une branche à partir de `main`.
2. Avant d'ouvrir la *pull request* :
   ```powershell
   cargo fmt
   cargo clippy -- -D warnings
   cargo build --release
   ```
3. Décris ce que change ta PR et comment tu l'as testée.

Le code et l'interface sont en français. Les noms de variables et les commentaires aussi :
garde ce style pour que le code reste homogène.

## Proposer un plugin

Un plugin suit le format décrit dans [plugins/README.md](plugins/README.md).
Il doit seulement **lire** des données, ne contenir aucun secret écrit en dur (utiliser un
paramètre de type `secret`) et avoir un `README.md` qui explique ce qu'il fait.

## Licence

En contribuant, tu acceptes que ta contribution soit publiée sous les licences MIT et
Apache 2.0, comme le reste du projet.
