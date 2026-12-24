# Hold, lot 7 : avec Berth

Date : 2026-12-24 · État : **conception validée par le propriétaire le 2026-12-24**. Les points marqués **(R)** ont été choisis en écrivant et restent à confirmer à la relecture.

## Intention

Le dock de Berth ouvre Hold comme son gestionnaire de fichiers, et « afficher dans le dossier » y montre le fichier. Le lot se fait en parallèle du lot 6 (Paramètres) : il évite ce que le lot 6 touche.

## Objectifs

- `hold.exe`, `hold.exe "<dossier>"` et `hold.exe --select "<chemin>"` marchent, que Hold soit fermé ou ouvert.
- Une seule fenêtre Hold, donc un seul programme qui écrit les réglages et l'index.
- Berth propose « Hold » et le trouve seul.

## Hors du lot

Le thème et l'accent de Berth (après le lot 6, qui apporte le choix du thème), un installateur commun, Hold comme gestionnaire par défaut de Windows, le passage des mises à jour au banc avec Berth.

## Contraintes

- Rien qui touche le disque sur le fil de la fenêtre ; l'état ne touche jamais le disque.
- Une version de développement reste séparée de la version installée (identifiant `dev.hold.app.dev`).
- Un Hold qui se ferme peut garder son processus 63 s, le temps d'arrêter une copie (`OPS_STOP` + `OPS_STOP_MORE`).

## Approches

| | Approche | Pour | Contre |
|---|---|---|---|
| **A (choisie)** | `tauri-plugin-single-instance`, comme Berth | Peu de code ; donne à la fenêtre ouverte le droit de passer devant | Ne sait rien d'un Hold qui se ferme : l'annonce de fermeture de Berth est reprise |
| B | Un canal à nous entre processus | Plus de contrôle | Du code Windows à maintenir, sans gain visible |

## Hold

### La ligne de commande

| Lancement | Effet |
|---|---|
| `hold.exe` | La fenêtre passe devant (restaurée si elle est réduite), sans nouvel onglet |
| `hold.exe "D:\Projets"` | Un nouvel onglet à droite de ceux du volet actif ; un onglet affiché déjà sur ce dossier est repris à la place |
| `hold.exe --select "D:\a\f.txt"` | Pareil pour `D:\a`, le curseur sur `f.txt`, qui n'est pas marqué |

- Hold fermé : il démarre avec sa session et fait la même chose.
- `--select` sur un dossier le montre dans son parent ; sur une racine (`D:\`), il ouvre la racine.
- `D:` seul est la racine `D:\` **(R)** : Berth retire la barre finale des chemins.
- Un chemin relatif part du dossier d'où la commande est lancée. Une option inconnue est ignorée ; `--select` sans chemin vaut `hold.exe` seul.
- Les majuscules ne comptent pas pour retrouver le fichier.

### Quand ça ne se passe pas bien

| Cas | Ce que fait Hold |
|---|---|
| Le fichier n'existe plus | Son dossier s'ouvre, alerte « Ce fichier n'existe plus : D:\a\f.txt » |
| Son dossier n'existe plus | Le premier parent qui existe, avec l'alerte d'aujourd'hui |
| Le fichier est caché et les fichiers cachés ne sont pas montrés **(R)** | Le dossier s'ouvre, alerte « f.txt est caché : affichez les fichiers cachés pour le voir. » Le réglage ne change pas |
| L'onglet repris a un filtre rapide **(R)** | `--select` retire le filtre |
| Une fenêtre attend une réponse (copie, suppression, conflit, mot de passe, compte, Alt F7) | Hold passe devant ; la demande est faite quand la fenêtre se ferme, plusieurs demandes dans leur ordre |
| La visionneuse ou la liste de Ctrl F est ouverte **(R)** | Elle se ferme et la demande est faite |
| Hold se ferme | Le nouveau Hold attend sa fin, puis démarre. Après 75 s, il laisse le plugin décider |

Hold qui installe sa mise à jour n'annonce pas sa fermeture **(R)** : si l'installation échoue il reste ouvert, et l'annonce ne pourrait pas être retirée.

## Berth

- `FileManager` gagne `{ "kind": "hold", "exe": "…" }`. Ouvrir : `"<dossier>"` ; montrer : `--select "<chemin>"`.
- Réglages, page Dock : « Hold » dans la liste, après « Explorateur de fichiers ». Le choisir remplit « Programme » avec le `hold.exe` trouvé ; non trouvé, le champ est vide et rien n'est enregistré, comme pour Total Commander.
- La recherche de `hold.exe` : `InstallLocation` (entre guillemets) sous `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Hold`, puis `%LOCALAPPDATA%\Hold`. Clé et valeur lues sur un PC avec Hold 0.5.0 installé.
- L'Explorateur reste le choix par défaut, et prend le relais si Hold ne démarre pas (déjà fait pour tout gestionnaire).
- La version des réglages passe de 19 à 20 : un Berth plus ancien laisse alors le fichier tel quel, au lieu de le juger illisible et de repartir des valeurs par défaut.

## Ordre et recouvrement avec le lot 6

PR A dans Hold, une version de Hold, puis PR B dans Berth. Côté Hold, le lot ne touche ni `settings/`, ni `keymap.rs`, ni les vues. `app.rs`, `main.rs`, `Cargo.lock` et `state/intents.rs` peuvent se croiser avec le lot 6 ou `feat/search-in-folder`.
