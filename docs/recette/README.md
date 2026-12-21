# Recettes

Une note par passage au banc : le build testé, ce qui a été mesuré, ce qui reste à voir. Les captures restent en local, hors git.

## Le build

L'installeur NSIS de release, non signé, se construit dans la CI à la demande : workflow « Build Windows » (`.github/workflows/build-windows.yml`), lancé en poussant un commit sur une branche `build/**` (`git push origin feat/lot-1:build/lot-1`), ou par `gh workflow run build-windows.yml --ref <branche>` une fois le fichier sur main. L'artefact `hold-<sha court>-setup` contient `Hold_<version>_x64-setup.exe` et est gardé 14 jours. L'installation est par utilisateur, sans droits administrateur. Windows SmartScreen prévient qu'il ne connaît pas l'éditeur : l'installeur n'est pas signé avant le lot 7.

Noter dans la fiche le commit et le nom de l'artefact : ce sont eux qui disent ce qui a été mesuré.

## Le dossier du banc

`tools/bench/hold-bench.ps1` crée `%TEMP%\hold-bench\100k` : 100 000 fichiers vides aux noms variés (des numéros pour le tri naturel, des accents, plusieurs extensions et aucune) et 500 dossiers. Le script est idempotent : relancé, il ne crée que ce qui manque. `-Clean` supprime `%TEMP%\hold-bench`.

```powershell
powershell -ExecutionPolicy Bypass -File tools\bench\hold-bench.ps1
powershell -ExecutionPolicy Bypass -File tools\bench\hold-bench.ps1 -Clean
```

La première création prend environ une minute et demie. Le dossier se crée avant la mesure, jamais pendant.

## Les règles du banc

Reprises de Berth (`docs/recette/README.md` de Berth : rien ne se joue pendant que le propriétaire se sert de sa machine, et la fenêtre testée est au premier plan) :

- **Machine au repos.** Rien ne compile, rien ne synchronise, rien ne s'indexe pendant une mesure : pas de build, pas de `cargo`, pas de copie de fichiers en cours ; l'antivirus n'analyse pas `%TEMP%\hold-bench`. Attendre que le processeur retombe après le lancement de Windows ou d'un gros programme.
- **Fenêtre au premier plan.** Hold est la fenêtre active pendant toute la mesure, sans autre fenêtre par-dessus ; une fenêtre en arrière-plan est ralentie par Windows et WebView2.
- **Trois passages.** Chaque mesure se fait trois fois ; la fiche garde les trois chiffres, et la cible se lit sur le plus lent. Un passage troublé (une notification, une mise à jour) se refait plutôt que de se noter.
- **À froid et à chaud.** Le démarrage à froid se mesure après un redémarrage de Windows ou, à défaut, après avoir quitté Hold depuis au moins une minute. L'ouverture du dossier de 100 000 fichiers se mesure dans un Hold déjà ouvert, sur un autre dossier.

## Les temps de Hold (`HOLD_TRACE=1`)

Lancé avec la variable `HOLD_TRACE=1`, Hold écrit ses temps dans `%APPDATA%\Hold\trace.log` (`%APPDATA%\Hold-dev\trace.log` pour un build de développement). Un build de release n'a pas de console : le fichier est le seul endroit où les lire.

```powershell
$env:HOLD_TRACE = '1'
& "$env:LOCALAPPDATA\Hold\hold.exe"      # le dossier d'installation par défaut
Get-Content "$env:APPDATA\Hold\trace.log" -Tail 20
```

| Ligne | Ce qu'elle mesure |
|---|---|
| `trace: start to first rows N ms` | du lancement du processus aux premières lignes publiées : le démarrage à froid |
| `trace: first rows N ms, K entries: <dossier>` | du début d'un listage à ses premières lignes publiées |
| `trace: listed N ms, K entries: <dossier>` | du début d'un listage au dossier entier trié |
| `trace: intent to snapshot N µs` | d'une intention (une touche) à l'instantané publié, côté Rust |
| `trace: icon <clé> 200 N ms` | une image demandée par la vue (protocole `hold-icon`) et servie : `t:` icône d'un type, `f:` icône propre d'un fichier, `m:` miniature |
| `trace: icon <clé> 404 N ms` | une image demandée et sans réponse du shell (ou abandonnée par une navigation) : la ligne garde son icône de remplacement |
| `trace: icon <clé> timeout N ms` | une image toujours sans réponse après 10 s (écrit à la requête suivante) |

Les miniatures gardées sur disque sont dans `%LOCALAPPDATA%\dev.hold.app\thumbs`, hors du dossier d'installation.

Ces temps s'arrêtent à la publication : le dessin dans la WebView n'y est pas. `intent to snapshot` est donc la part de Rust dans « une touche jusqu'au curseur dessiné », pas toute la mesure.
