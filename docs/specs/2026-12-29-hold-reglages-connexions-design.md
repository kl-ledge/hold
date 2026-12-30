# Paramètres et connexions : une vue plus claire, des sous-dossiers

Date : 2026-12-29 · État : **approuvé par le propriétaire le 2026-12-29**, maquette comprise. Codé sur la branche `feat/connection-folders` ; la recette sous Windows reste à faire ([`2026-12-29-reglages-connexions.md`](../recette/2026-12-29-reglages-connexions.md)).

Maquette : [`docs/mockups/reglages-connexions/index.html`](../mockups/reglages-connexions/index.html), cliquable, à ouvrir dans un navigateur ; « Vue actuelle » y montre l'écran d'aujourd'hui. Elle est faite avec le HTML et le CSS de Hold. Les premières propositions sont dans [`propositions.html`](../mockups/reglages-connexions/propositions.html).

Complète les specs du [lot 6](2026-12-24-hold-lot-6-design.md), des [sources distantes](2026-12-23-hold-sources-distantes-design.md) et des [bastions](2026-12-29-hold-bastions-design.md). Ce qui suit remplace leur disposition de Paramètres ; leurs règles restent, sauf celles nommées ici.

**(P)** marque ce que le propriétaire a demandé ou validé dans la maquette, **(E)** un choix proposé, à corriger s'il ne convient pas.

## Intention

Le propriétaire n'aime pas la manière dont s'affichent les réglages et les connexions. **(P)** Aujourd'hui, quinze rubriques se suivent sans ordre visible, une commande est loin de son libellé, et Connexions serre trois colonnes dans la fenêtre : rubriques, liste, formulaire. Les groupes n'ont qu'un niveau.

### Buts

- Des rubriques rangées par familles, des réglages en blocs, la commande à droite de son libellé. **(P)**
- Une liste des connexions sur toute la largeur, et une page par connexion. **(P)**
- Des dossiers et sous-dossiers de connexions : `Travail/Documents/Production`. **(P)**
- Le bastion d'une connexion réglé dans un seul champ, et un onglet pour les bastions. **(P)**

### Hors du lot

- Ajouter, retirer ou renommer un réglage.
- Réordonner les dossiers à la main : un nouveau dossier se place en dernier dans son parent. **(E)**
- L'import et l'export de connexions.

### Ce qui serait un échec

- Une connexion, un secret retenu ou un réglage perdu en passant à cette version.
- Un réglage d'aujourd'hui introuvable.
- Une connexion ouverte en direct alors qu'un bastion est choisi ou tapé.

## Approches

| Approche pour les connexions | Pour | Contre |
|---|---|---|
| Un arbre à gauche, la fiche à droite | Proche de l'écran actuel | Toujours trois colonnes ; les noms longs sont coupés |
| Des dossiers imbriqués, décalés | L'arborescence se voit | Essayé dans la maquette, écarté par le propriétaire : lignes et décalages alourdissent la liste |
| **Une liste plate, un bloc par dossier, son chemin en titre (retenue)** | Pleine largeur, tout aligné | Un dossier qui ne contient que des dossiers n'a pas de bloc : il se règle depuis les chemins |

| Approche pour le bastion | Pour | Contre |
|---|---|---|
| Un schéma ce PC → bastion → serveur | Montre le trajet | Prend de la place, écarté par le propriétaire |
| « Direct » ou « Par un bastion », puis une liste | Tout est visible | Quatre lignes pour un réglage souvent vide |
| **Un champ, comme « Dossier » (retenue)** | Une ligne ; vide, la connexion est directe | Il faut taper une adresse pour en créer un |

Les sous-dossiers s'enregistrent en **chemins** dans les clés d'aujourd'hui (`group`, `connectionGroups`), et non dans un arbre : pas de nouvelle version des réglages, et un Hold plus ancien lit le même fichier, où il montre un groupe nommé `Travail/Serveurs`.

## Les réglages

- Familles, dans cet ordre **(P)** : Général seul en tête ; **Apparence** (Affichage, Barre latérale, Volets et onglets) ; **Fichiers** (Favoris, Copies, Recherche et index, Archives, Visionneuse) ; **Réseau** (Connexions, Modifications non renvoyées, Anciens fichiers gardés) ; **Clavier** (Raccourcis clavier, Ligne de commande) ; **Hold** (À propos). Une icône par rubrique. ↑ ↓ suivent cet ordre ; les titres de famille ne prennent pas le clavier.
- La colonne fait 252 px, pour que « Modifications non renvoyées » tienne. Elle défile si la fenêtre est basse.
- La page est centrée, 820 px au plus. Chaque groupe est un bloc arrondi, son titre au-dessus, en casse normale ; une ligne par réglage, la commande à droite.
- Une liste ou un éditeur prend toute la largeur sous son libellé : Colonnes, Couleurs des fichiers, Étiquettes, Sections de la barre latérale, Favoris, Lecteurs indexés, Dossiers exclus, Éditeur.
- Raccourcis clavier, Modifications non renvoyées et Anciens fichiers gardés gardent leur page actuelle, sur toute la largeur.
- Textes, commandes, recherche, bannières, compteurs, ligne du bas et « Rétablir cette rubrique » ne changent pas.
- Fenêtre étroite : sous 1040 px, le libellé passe au-dessus de sa commande, un interrupteur seul reste sur la ligne ; sous 840 px, la colonne fait 184 px. Sous 560 px de hauteur, le titre défile avec la page. Ce sont les seuils actuels.

## La liste des connexions

- En haut : « Connexions », « Nouveau dossier », « Nouvelle connexion » ; dessous, les onglets « Connexions · 8 » et « Bastions · 2 », puis le filtre « Nom, adresse, dossier ou bastion ». La phrase d'introduction actuelle n'est plus montrée ; « Chercher un réglage » la connaît toujours.
- Les connexions sans dossier d'abord, sans titre. Puis un bloc par dossier qui contient des connexions, et un par dossier vide sans sous-dossier. Un parent vient avant ses enfants.
- Une ligne : icône du type, nom, adresse, bastion s'il y en a un (« Bastion introuvable » en refus s'il a disparu), type. Un clic ou Entrée ouvre sa page. ↑ ↓ vont d'une ligne à l'autre sans ouvrir ; Alt ↑ et Alt ↓ la déplacent dans son dossier.
- Un clic sur le nom du dossier replie son bloc. Le repli dure le temps de la fenêtre, comme aujourd'hui.
- Le filtre lit aussi le chemin du dossier et le nom du bastion. Pendant qu'il est rempli, rien n'est replié, les dossiers sans résultat disparaissent et Alt ↑ ↓ ne déplacent rien : la voisine peut être cachée. **(E)**
- Sans aucune connexion, le choix du type s'ouvre de lui-même, comme aujourd'hui ; « Annuler » montre la liste vide.

### Les dossiers

- Le titre d'un bloc est son chemin, `Travail / Documents / Production`. Au survol ou au clavier, « Sous-dossier » apparaît à droite ; « … » y est toujours.
- Un clic sur un parent dans le chemin, un clic sur « … » ou un clic droit ouvrent le même menu : « Nouveau sous-dossier », « Nouvelle connexion ici », « Renommer », « Déplacer vers… », « Supprimer le dossier ».
- Un nouveau dossier s'appelle « Nouveau dossier », numéroté « (2) », « (3) »… si le nom est pris, et son nom s'édite tout de suite. Entrée garde, Échap rend le nom d'avant.
- Un nom ne peut pas être vide (« Indiquez un nom. »), contenir `/` (« Un nom de dossier ne peut pas contenir /. ») ni être déjà pris dans le même parent, sans tenir compte de la casse (« Un dossier porte déjà ce nom. »).
- Renommer ou déplacer un dossier emmène ses sous-dossiers et ses connexions. Un dossier ne va pas dans lui-même ni dans un de ses sous-dossiers. Si le nom est pris à l'arrivée, il est numéroté.
- Supprimer un dossier ne supprime aucune connexion : ses connexions et ses sous-dossiers remontent dans son parent, ou à la racine. Un sous-dossier qui y trouve son homonyme fusionne avec lui. Pas de question, comme aujourd'hui.
- Glisser une connexion sur une ligne la place à cet endroit ; sur un bloc, à la fin de ce dossier ; sur un nom du chemin, dans ce parent ; ailleurs, hors de tout dossier. Un dossier se glisse par son titre, sur les mêmes cibles ; une ligne vaut alors son bloc. Une cible refusée ne s'allume pas.
- Tant que `settings.json` ne se lit pas, rien de cela n'agit.

### Ailleurs dans Hold

- **Fenêtre des lecteurs** (Alt F1, Alt F2) : le titre d'un groupe est son chemin, « Travail / Serveurs ». Les chiffres 1 à 9 suivent l'ordre affiché.
- **Barre latérale** : les dossiers s'imbriquent et se replient, 18 px par niveau. Un dossier replié s'allume pour la connexion ouverte qu'il contient, même plus bas. Un dossier sans connexion à montrer n'a pas de ligne. Hold se souvient des dossiers repliés (`connectionGroupsFolded`, leurs chemins) : le repli suit un dossier renommé ou déplacé, et part avec un dossier supprimé.

## La page d'une connexion

- « ‹ Connexions » revient à la liste, là où on l'avait laissée, le clavier sur la ligne. Le titre est le nom ; « Dupliquer » et « Supprimer… » à droite.
- Deux blocs, **Serveur** et **Identification** :

| Type | Serveur | Identification |
|---|---|---|
| SFTP | Nom, Adresse, Bastion, Dossier | Authentification, clé ou mot de passe, Retenir, Empreinte de l'hôte |
| FTP | Nom, Adresse, Chiffrement, Bastion, Proxy, Mode, Dossier | Anonyme, Mot de passe, Retenir |
| S3 | Nom, Adresse, Service, Point d'accès, Région, style d'adresse, Bastion, Dossier | Accès, Profil ou clés, Retenir |
| SMB | Nom, Adresse, Lettre de lecteur, Dossier | Compte, Utilisateur, Mot de passe, Retenir, Oublier |

- Les champs, leurs textes, leurs refus et leurs règles sont ceux d'aujourd'hui.
- La barre du bas garde « Tester », sa ligne, « Ouvrir dans le volet », « Annuler », « Appliquer » ou « Créer ».
- **« Créer » et « Appliquer » restent sur la page (E)**, alors que la maquette revient à la liste : la ligne de résultat s'y lit, et « Ouvrir dans le volet » devient actif juste après « Créer » (décision 06ad4dfe).
- **Une nouvelle connexion commence par le choix du type, avec les cartes actuelles (E)**, et non par la ligne « Type » de la maquette : c'est le parcours déjà validé, et 1 à 4 y choisissent au clavier.
- Quitter une page modifiée pose la question actuelle. Échap sur une page revient à la liste, avec cette question s'il le faut ; sur la liste, il ferme la fenêtre. **(E)**
- « Annuler » abandonne les changements et revient à la liste, sans question, pour une connexion nouvelle ou enregistrée. **(P, maquette)** Aujourd'hui, il reste sur la fiche. La page d'un bastion fait pareil.
- F4 dans la fenêtre des lecteurs ouvre la page de la connexion ; « Gérer les connexions… », la liste.
- Une connexion supprimée ailleurs pendant qu'elle est ouverte ramène à la liste.

### « Dossier »

Un champ de texte qui propose les dossiers existants. `/` fait un sous-dossier, un dossier absent est créé à l'enregistrement, vide veut dire hors de tout dossier. Les espaces autour des noms et les `/` en trop sont retirés. Un dossier connu sous une autre casse est repris tel qu'il est écrit. Sous le champ : « Un dossier qui n'existe pas est créé. « / » fait un sous-dossier : Travail/Documents/Production. »

### « Bastion »

Il remplace « Passer par », en SFTP, S3 et FTP ([S3 et FTP](2026-12-29-hold-bastions-s3-ftp-design.md)).

- **Vide** : connexion directe. « Aucun, connexion directe » en gris, et « Vide : Hold se connecte directement au serveur. » dessous.
- **Choisir** : le champ ouvre la liste, « Aucun, connexion directe » puis les bastions avec leur adresse. Taper filtre par nom ou adresse. ↑ ↓, Entrée, Échap ; à l'ouverture, le choix actuel est sélectionné. La croix retire le bastion.
- **Choisi** : « Hold passe par alice@bastion.exemple.fr, puis ouvre le serveur. »
- **Créer** : une adresse (`utilisateur@hôte`, ou un hôte avec un point) inconnue ajoute « Créer le bastion alice@192.0.2.8 ». Le bastion est enregistré tout de suite, avec l'agent SSH et l'hôte pour nom, puis choisi. Le nom est numéroté si besoin, et `:` y devient `-` pour une adresse IPv6. Un nom de `~/.ssh/config` s'écrit `utilisateur@nom`, ou s'ajoute dans l'onglet Bastions. Dessous s'ajoute « Nouveau bastion, avec l'agent SSH : il se règle dans l'onglet Bastions. » Un refus de Rust se lit sous le champ. Annuler ensuite la connexion ne retire pas le bastion.
- **Ligne active pendant la frappe (E)** : le bastion dont le nom ou l'adresse est exactement le texte ; sinon « Créer le bastion… » si elle est proposée ; sinon la première. Taper `alice@192.0.2.8` puis Entrée ne choisit donc jamais `alice@192.0.2.80`.
- **Quitter le champ sans choisir (E)** : un nom ou une adresse exacts sont choisis, un champ vidé veut dire aucun bastion. **Tout autre texte reste dans le champ, en refus** : « Ce bastion n'existe pas encore : Entrée le crée. » pour une adresse, sinon « Aucun bastion de ce nom. Tapez utilisateur@serveur pour en créer un. » Échap rend le choix d'avant.
- **Tant qu'un texte est en refus (E)**, « Créer », « Appliquer », « Tester » et « Ouvrir dans le volet » n'envoient rien et ramènent au champ. La page compte comme modifiée : la quitter pose la question. La maquette, elle, crée le bastion en quittant le champ ou abandonne le texte ; une adresse à moitié tapée serait enregistrée, ou la connexion partirait en direct sans le dire.
- **`ProxyJump`** de `~/.ssh/config`, suivi quand rien n'est choisi : « Selon ~/.ssh/config » et l'adresse trouvée remplacent « Aucun, connexion directe », avec la phrase actuelle dessous.
- **Disparu** : « Bastion introuvable », en refus, avec la phrase actuelle. La connexion ne s'ouvre pas en direct.
- Changer de bastion fait oublier le mot de passe retenu pour l'ancien chemin, comme aujourd'hui.

## Les bastions

- L'onglet « Bastions » : une phrase, « Un bastion est un serveur SSH par lequel Hold passe pour en atteindre d'autres. », puis un bloc par bastion : nom, adresse, authentification, et « Mène à » avec un bouton par connexion, ou « Aucune connexion ne passe par lui. »
- « Ajouter un bastion » ouvre la fenêtre actuelle, avec « Tester » ; une fois ajouté, sa page s'ouvre. **(E)**
- Un clic ouvre sa page : Serveur (Nom, Adresse), Identification, « Connexions qui passent par lui ». Tests, questions, refus de supprimer un bastion utilisé : comme aujourd'hui.
- La section repliable sous la liste disparaît. `bastionsFolded` reste lu et réécrit, pour un Hold plus ancien, sans effet ici.

## Les réglages enregistrés

- `connectionGroups` et `group` portent des chemins séparés par `/`. À la lecture, chaque chemin est nettoyé, les parents manquants sont ajoutés, et la liste est mise dans l'ordre d'affichage.
- `SETTINGS_VERSION` ne change pas.
- Un groupe d'aujourd'hui dont le nom contient déjà `/` devient un sous-dossier. Ses connexions y restent.
- Aucun secret n'est touché : ils sont liés à l'identifiant de la connexion, qui ne change pas.

## Vérification

- Sous Linux : les dossiers (Rust), les vues (Vitest), le rendu comparé à la maquette en sombre, en clair, à 1280, 1000, 760 et 680 px.
- Sous Windows seulement, par le propriétaire : la mise à jour avec de vraies connexions, le glisser-déposer dans WebView2, un bastion créé depuis le champ puis ouvert. Une recette le dit ligne par ligne.
