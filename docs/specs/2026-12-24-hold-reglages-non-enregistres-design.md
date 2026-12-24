# Hold : les réglages qui ne peuvent pas être enregistrés

Date : 2026-12-24 · Lot suivant (pas la 0.8.1) · Maquettes : [`docs/mockups/non-enregistre/`](../mockups/non-enregistre/).

**État : validée par le propriétaire le 2026-12-24.**
- Le principe, l'endroit, le délai, le texte du bandeau et ses deux boutons : réponse de 20:41Z, transmise par coord dans qitem-20261224204107-f6d65d9bda6600cb, sur la proposition de dev-rust (qitem-20261224203924-a8d0325a).
- Le reste, tel qu'écrit ici (les raisons en français, ce que font les boutons, les textes de la ligne du bas et la ligne technique) : réponse A, « textes validés tels quels » (ffd92270), transmise par pilot-lead dans qitem-20261224221854-05574313, sur `docs/settings-not-saved` 2d6a898.

## Le cas

Depuis `fix/settings-save-retry` (dev-rust), un enregistrement de `settings.json` qui échoue ne perd plus le changement : le fil des réglages réessaie chaque seconde. Un échec qui dure, comme un dossier en lecture seule ou un disque plein, ne se voyait jusqu'ici que dans le journal. Pendant ce temps, les réglages marchent en mémoire jusqu'à la fermeture de Hold.

## Quand, et où

- **Le déclencheur :** après **5 échecs de suite**, soit environ 5 s, l'état du fichier passe à `NotSaved { reason }`.
- **L'endroit :** le bandeau s'affiche **dans la fenêtre Paramètres seulement**, jamais dans la fenêtre des fichiers.
  - Il se place en tête de la rubrique ouverte, quelle qu'elle soit, sous son en-tête, comme le bandeau du fichier cassé.
  - S'il y a d'autres bandeaux (notes de `keymap`, fichier mis de côté), il passe au-dessus d'eux.
  - Ouvrir Paramètres pendant que l'état dure le montre aussitôt.
- **La disparition :** il disparaît **au premier enregistrement réussi**, que ce soit par le réessai automatique ou par Réessayer.
- **Le fichier cassé :** quand `settings.json` ne se lit plus, Hold n'enregistre de toute façon rien, et le bandeau rouge garde la place. Les deux bandeaux ne s'affichent jamais ensemble.

## Le bandeau

C'est le bandeau ambre des notes (`--warn`, `Notes.dc.html` du lot 6), avec son icône et la même taille.

- **Titre (validé) :**
  « Les réglages ne peuvent pas être enregistrés : <raison>. Ils restent valables jusqu'à la fermeture de Hold. »
- **Ligne de détail, en Geist Mono 11 px :** le chemin du fichier, puis le message de Windows tel qu'il est rendu, avec son numéro. Par exemple :
  `C:\Users\moi\AppData\Roaming\Hold\settings.json · There is not enough space on the disk. (os error 112)`
  C'est le même principe que la raison du lecteur dans le bandeau du fichier cassé.
- **Boutons (validés) :** « Réessayer » (principal, corail) et « Ouvrir le dossier ».

### Comment s'écrit la raison

La raison est un groupe nominal en minuscule, sans point final, placé dans le titre. Elle vient de l'erreur de l'enregistrement : son `io::ErrorKind`, ou son code Windows quand il est plus précis.

| Erreur | Raison écrite |
|---|---|
| Disque plein : `StorageFull`, codes 112, 39 | le disque est plein |
| Support protégé : `ReadOnlyFilesystem`, code 19 | le support est protégé en écriture |
| Accès refusé : `PermissionDenied`, code 5 | Windows refuse l'écriture du fichier |
| Fichier pris par un autre programme : code 32 ou 33 | un autre programme utilise le fichier |
| Dossier disparu : `NotFound`, code 3 | le dossier des réglages est introuvable |
| Autre, avec un code | erreur de Windows <code>, par exemple « erreur de Windows 1392 » |
| Autre, sans code | erreur inconnue |

Le message de Windows reste toujours dans la ligne de détail. La raison écrite ne fait que le résumer.

Pourquoi l'erreur 5 ne nomme pas le dossier : un `settings.json` marqué lecture seule fait échouer le remplacement du fichier avec l'erreur 5, et non 19. C'est alors le fichier qui est en cause. Et sous Windows, l'attribut lecture seule d'un dossier n'empêche pas d'y écrire. « Windows refuse l'écriture du fichier » reste juste dans les deux cas.

**Option pour le développement, hors maquette :** dev-rust peut distinguer le cas d'un `settings.json` qui porte l'attribut lecture seule (en le lisant après une erreur 5) et écrire alors « le fichier est en lecture seule ». Ce n'est pas exigé : sans cette distinction, la raison de l'erreur 5 suffit.

### Ce que font les boutons

- **Réessayer :**
  - Hold tente l'enregistrement tout de suite, sans attendre la seconde du fil.
  - Pendant la tentative, le bouton est grisé et le bandeau ne bouge pas. Pas d'animation : la tentative dure moins d'une seconde.
  - Si elle réussit, le bandeau disparaît et la ligne du bas reprend son texte habituel.
  - Si elle échoue, le bandeau reste, avec la raison et le détail de ce nouvel échec. Le réessai automatique continue chaque seconde, comme avant.
- **Ouvrir le dossier :**
  - L'Explorateur ouvre `%APPDATA%\Hold\` avec `settings.json` sélectionné, comme le fait déjà le bandeau du fichier mis de côté (`settings_show_backup`).
  - Si le dossier n'existe plus, l'Explorateur ouvre `%APPDATA%`.
  - Un échec ne va qu'au journal.

### La ligne du bas

Tant que le bandeau est là, la ligne du bas ne peut plus dire « Les changements sont enregistrés aussitôt. », puisque ce serait faux.

- **Après un changement**, son message habituel garde la forme du lot 6 et ajoute « Pas encore enregistré. ». Par exemple : « Fichiers cachés et système : masqués. Pas encore enregistré. »
  - La coche passe en ambre.
  - Annuler marche comme d'habitude, en mémoire.
- **Après Annuler**, le texte « Annulé : … » du lot 6 reçoit aussi « Pas encore enregistré. », sans bouton, et la coche reste ambre. Par exemple : « Annulé : Thème revient à Sombre. Pas encore enregistré. » La ligne du bas ne dit ainsi jamais le contraire de la réalité.
- **Sans changement récent :** « Les changements valent jusqu'à la fermeture de Hold. »
- **Les 5 premières secondes :** avant que le bandeau apparaisse, la ligne du bas garde son texte habituel, par exemple « Fichiers cachés et système : masqués. » avec la coche verte, même si les premiers essais ont déjà échoué. C'est voulu : le délai de 5 échecs, validé, évite d'alarmer pour un fichier pris un instant par un antivirus ou une synchronisation. Le texte ne change qu'au moment où le bandeau s'affiche ; un changement déjà affiché reçoit alors « Pas encore enregistré. ».

Ces trois textes sont validés avec le reste.

## Ce que montrent les maquettes

- `Parametres.dc.html` : une copie de celle du lot 6, avec deux scènes de plus, `non-enregistre` et `non-enregistre-autre`. La copie retire aussi « ou Créé, au choix » des Attributs, comme la PR 7. `lot-6/` ne change pas.
- **Les cadres :**
  - le disque plein, dans Affichage, en sombre et en clair ;
  - une autre erreur (« erreur de Windows 1392 »), en sombre. Son titre passe sur deux lignes.
- **Les captures**, dans [`captures/`](../mockups/non-enregistre/captures/) :
  - `disque-plein-sombre.png` ;
  - `disque-plein-clair.png` ;
  - `autre-erreur-sombre.png`.

**Non dessinés :**
- Réessayer pendant une tentative ;
- la ligne du bas sans changement récent ;
- le bandeau dans une fenêtre étroite. Il y suit la règle des bandeaux de la 0.8.1 : les boutons passent dessous.

## Pour le développement (indicatif)

- **Côté moteur, `hold-engine` (`settings_file.rs`) :**
  - un compteur d'échecs de suite, remis à zéro par un succès ;
  - à 5, l'état passe à `SettingsFile::NotSaved { reason }`, envoyé à la fenêtre Paramètres, puis il revient à l'état normal au premier succès ;
  - `reason` porte l'`ErrorKind`, le code Windows et le message.
  - La raison en français se forme côté vue, d'après le tableau ci-dessus.
- **Une commande `settings_save_now`** pour Réessayer.
- **« Ouvrir le dossier »** reprend `settings_show_backup` avec le chemin de `settings.json`.
- **Côté vue, `SettingsWindow.tsx` :** un `Banner tone="warn"` de plus, placé avant les autres. La ligne du bas lit le même état.
- **Dans la ligne de détail**, une espace insécable (U+00A0) sépare « error » de son code, pour que « (os error 112) » ne se coupe jamais en fin de ligne.
