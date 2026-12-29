# Recette des réglages et des connexions

Spec : [`../specs/2026-12-29-hold-reglages-connexions-design.md`](../specs/2026-12-29-hold-reglages-connexions-design.md) · Plan : [`../plans/2026-12-29-hold-reglages-connexions.md`](../plans/2026-12-29-hold-reglages-connexions.md) · Maquette : [`../mockups/reglages-connexions/`](../mockups/reglages-connexions/index.html).

À jouer par le propriétaire, dans le Hold installé, sous Windows. Chaque ligne reçoit son résultat (« oui », ou « non : … » avec ce qui a été vu). **Une case vide veut dire : pas encore vu.**

Noms : seulement des noms inventés dans cette fiche et dans les captures, même si l'essai se fait sur de vrais serveurs. Ici : le bastion est `bastion.exemple.fr`, le serveur derrière lui `srv-interne.exemple.lan`, le compte `alice`. Une capture qui montre un vrai nom ou une vraie adresse reste hors du dépôt.

## Ce qui a été essayé, et ce qui ne l'a pas été

- **Essayé automatiquement, sous Linux :** les tests du code, les vues sans navigateur, et des images des écrans (sombre et clair, de 1280 × 800 à 720 × 420) faites avec de fausses données.
- **Pas essayé :** rien sous Windows, rien dans la fenêtre de Hold, aucun vrai serveur. Le glisser-déposer, en particulier, n'a jamais été fait avec une vraie souris dans WebView2.

## Le build

| | |
|---|---|
| Commit et artefact (`hold-<sha court>-setup`), version | |
| PC, Windows (version), écran (échelle) | |
| Date, qui a joué la fiche | |

## Avant d'installer

Dans le Hold actuel, garder :

- au moins trois connexions : deux dans un même groupe, et une sans groupe ;
- aucun groupe nommé « Travail », « Bureau » ou « Essai » (la fiche crée ces dossiers) ;
- une connexion SFTP par mot de passe avec « Retenir » cochée, ouverte une fois ;
- si possible, un bastion déjà réglé et une connexion qui passe par lui.

Noter leurs noms, leurs groupes et leur ordre. Faire une copie de `%APPDATA%\Hold\settings.json`.

Pour la partie 7, il faut en plus : le service « OpenSSH Authentication Agent » de Windows démarré, avec une clé ajoutée (`ssh-add`), et le fichier de cette clé ; un bastion qui accepte cette clé et qui n'est pas encore dans les bastions de Hold ; une connexion SFTP directe (sans bastion) vers un serveur qu'il joint.

## 1. Passer à la nouvelle version

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 1.1 | Installer par-dessus, ouvrir Paramètres › Connexions | Toutes les connexions sont là, dans le même ordre ; chaque groupe est devenu un dossier du même nom | |
| 1.2 | Ouvrir la connexion au mot de passe retenu | Elle s'ouvre sans redemander le mot de passe | |
| 1.3 | Ouvrir la connexion qui passe par un bastion | Elle s'ouvre par le bastion, sans rien redemander de retenu | |
| 1.4 | Parcourir les autres rubriques de Paramètres | Chaque réglage d'avant est là, avec sa valeur | |

## 2. La fenêtre Paramètres

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 2.1 | Ctrl , | Les rubriques sont rangées par familles : Général, puis Apparence, Fichiers, Réseau, Clavier, Hold ; chacune a son icône ; sans compteur à côté, chaque nom se lit en entier, dont « Modifications non renvoyées » | |
| 2.2 | Cliquer une rubrique, puis ↑ ↓, puis Ctrl Tab | On passe de rubrique en rubrique dans l'ordre affiché, sans s'arrêter sur les titres de famille | |
| 2.3 | Ouvrir Affichage, Copies, Recherche et index | Chaque groupe est un bloc arrondi avec son titre au-dessus ; la commande est à droite de son libellé ; une liste ou un éditeur prend toute la largeur sous le sien | |
| 2.4 | « Chercher un réglage » : taper « vitesse », Entrée ; puis effacer la recherche par sa croix | La rubrique « Copies » s'ouvre sur son réglage « Vitesse » | |

## 3. La liste des connexions

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 3.1 | Ouvrir Connexions | La liste prend toute la largeur : les onglets « Connexions · n » et « Bastions · n », le filtre, puis un bloc par dossier avec son chemin en titre ; les connexions sans dossier sont en premier | |
| 3.2 | ↑ ↓ sur les lignes, puis Entrée ; revenir par « ‹ Connexions » | Le curseur va d'une ligne à l'autre sans rien ouvrir ; Entrée ouvre la page de la connexion | |
| 3.3 | Alt ↑, Alt ↓ sur une ligne d'un dossier qui en a deux | La connexion monte ou descend dans son dossier | |
| 3.4 | Cliquer le nom d'un dossier, puis recliquer | Le bloc se replie, puis se déplie | |
| 3.5 | Replier un dossier ; Ctrl F, taper son nom ; puis, s'il y a un bastion, le nom du bastion | Seules les lignes qui correspondent restent, les dossiers repliés sont ouverts | |
| 3.6 | Taper un texte qui ne correspond à rien ; puis vider le filtre et redéplier le dossier | « Aucune connexion ne correspond. » ; le filtre vidé, toute la liste revient | |

## 4. Dossiers et sous-dossiers

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 4.1 | « Nouveau dossier », taper « Travail », Entrée | Un bloc apparaît en bas, son nom d'abord en champ ; il garde « Travail », avec « Dossier vide. Glissez-y une connexion. » | |
| 4.2 | Survoler le titre « Travail », « Sous-dossier », taper « Documents », Entrée ; de même sur « Documents » avec « Production » | Le titre du dernier bloc se lit « Travail / Documents / Production » ; « Travail » et « Documents », sans connexion à eux, n'ont pas de bloc | |
| 4.3 | « Nouveau dossier », Entrée ; recommencer | Les deux s'appellent « Nouveau dossier » puis « Nouveau dossier (2) » | |
| 4.4 | Sur « Nouveau dossier (2) », menu « … », « Renommer » : un nom vide, un nom avec `/`, puis « Nouveau dossier », chacun suivi d'Entrée ; puis Échap | « Indiquez un nom. », « Un nom de dossier ne peut pas contenir /. », « Un dossier porte déjà ce nom. » ; Échap rend le nom d'avant | |
| 4.5 | Ouvrir une connexion, « Dossier » : choisir « Travail / Documents », « Appliquer », « ‹ Connexions » ; de même pour une autre avec « Travail / Documents / Production » | Deux blocs, « Travail / Documents » et « Travail / Documents / Production », chacun avec sa connexion | |
| 4.6 | Cliquer « Travail » dans un de ces chemins, « Renommer », taper « Bureau », Entrée | Les titres deviennent « Bureau / Documents » et « Bureau / Documents / Production » ; les connexions suivent | |
| 4.7 | Cliquer « Documents » dans « Bureau / Documents / Production », Échap ; puis clic droit sur le titre « Bureau / Documents », Échap | Le même menu à chaque fois : « Nouveau sous-dossier », « Nouvelle connexion ici », « Renommer », « Déplacer vers… », « Supprimer le dossier » | |
| 4.8 | Sur « Bureau / Documents », « … », « Déplacer vers… », « À la racine » | La liste ne propose ni « Documents », ni « Production », ni « Bureau » où il est déjà ; les titres deviennent « Documents » et « Documents / Production » | |
| 4.9 | Sur « Documents », « … », « Déplacer vers… », « Bureau » | Les titres redeviennent « Bureau / Documents » et « Bureau / Documents / Production » | |
| 4.10 | Sur « Bureau / Documents », « … », « Supprimer le dossier » | Aucune question ; aucune connexion perdue : celle de « Documents » est dans « Bureau », et « Production » devient « Bureau / Production » avec la sienne | |
| 4.11 | Fermer Hold, le relancer, rouvrir Paramètres › Connexions | Les dossiers, même vides, et l'ordre sont les mêmes | |

## 5. Glisser-déposer

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 5.1 | Glisser une connexion sur une ligne d'un autre dossier | La cible s'allume ; la connexion se place à cet endroit | |
| 5.2 | La glisser sur le bloc « Nouveau dossier », puis sur « Bureau » dans le chemin « Bureau / Production », puis en dehors de tout bloc | Elle va à la fin de « Nouveau dossier », puis dans « Bureau », puis hors de tout dossier | |
| 5.3 | Glisser « Bureau / Production » par son titre sur le bloc « Nouveau dossier » | Il y entre avec son contenu : « Nouveau dossier / Production » | |
| 5.4 | Glisser une connexion sur le bloc « Nouveau dossier (2) », y créer un « Sous-dossier » (Entrée), puis glisser « Nouveau dossier (2) » par son titre sur ce sous-dossier | La cible ne s'allume pas et rien ne bouge | |

## 6. La page d'une connexion

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 6.1 | Ouvrir une connexion, puis « ‹ Connexions » | Deux blocs, « Serveur » et « Identification » ; au retour la liste est là où on l'avait laissée, le curseur sur la ligne | |
| 6.2 | « Nouvelle connexion », une touche de 1 à 4, puis « Annuler » | Le choix du type d'abord, puis la page de ce type ; « Annuler » revient à la liste sans question | |
| 6.3 | Ouvrir une connexion qui fonctionne ; dans « Dossier », choisir un dossier proposé, puis le remplacer par `Essai/Neuf` ; « Appliquer », « ‹ Connexions » | La connexion est dans le bloc « Essai / Neuf » ; les dossiers absents ont été créés | |
| 6.4 | La rouvrir, changer « Nom », Échap, puis Entrée | « Les changements de … ne sont pas appliqués. », « Rester » par défaut : Entrée garde la page et le changement | |
| 6.5 | « Annuler » | Retour à la liste sans question, le nom est celui d'avant | |
| 6.6 | « Nouvelle connexion », SFTP, l'adresse `sftp://alice@srv-interne.exemple.lan`, « Créer » | La page reste, avec « Créé. » ; « Ouvrir dans le volet » devient actif | |
| 6.7 | « Supprimer… » sur cette page, puis « Supprimer » | « Supprimer … ? » avec le nom de la connexion, boutons « Annuler » et « Supprimer » ; puis retour à la liste, sans elle | |

## 7. Le champ « Bastion » et l'onglet « Bastions »

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 7.1 | Ouvrir la connexion SFTP directe prévue ; dans « Bastion », taper `alice@bastion.exemple.fr` | La liste propose « Créer le bastion alice@bastion.exemple.fr » | |
| 7.2 | Entrée | Le bastion est créé et choisi ; dessous : « Hold passe par … » et « Nouveau bastion, avec l'agent SSH : il se règle dans l'onglet Bastions. » | |
| 7.3 | « Appliquer », puis « Ouvrir dans le volet » ; revenir ensuite à Paramètres | La connexion s'ouvre par le bastion (Hold peut demander de vérifier les clés des deux serveurs) ; la page est restée | |
| 7.4 | Remplacer le texte de « Bastion » par `bob@autre.exemple.fr` sans appuyer sur Entrée, puis « Tester » | Rien n'est envoyé ; le champ reprend le curseur : « Ce bastion n'existe pas encore : Entrée le crée. » | |
| 7.5 | Sélectionner ce texte, taper `rebond`, cliquer ailleurs sur la page ; puis revenir dans le champ, Échap | « Aucun bastion de ce nom. Tapez utilisateur@serveur pour en créer un. » ; Échap, depuis le champ, rend le bastion d'avant | |
| 7.6 | La croix du champ | La connexion redevient directe | |
| 7.7 | « Annuler » (la connexion garde son bastion), onglet « Bastions », ouvrir celui créé en 7.2 | Sa page | |
| 7.8 | Y choisir sa clé, « Tester », « Appliquer », « ‹ Bastions » | Le résultat de l'essai s'affiche ; retour à l'onglet sans question | |

## 8. Ailleurs dans Hold

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 8.1 | Dans la fenêtre des fichiers, Alt F1, puis Échap | Chaque dossier qui a des connexions a son chemin en titre, dont « Essai / Neuf » ; les chiffres 1 à 9 suivent l'ordre affiché | |
| 8.2 | Dans la fenêtre des fichiers, Alt F1, curseur sur une connexion, F4 ; revenir à la fenêtre des fichiers, Alt F1, G (sur un PC qui a un lecteur G:, G ouvre ce lecteur : cliquer « Gérer les connexions… » à la place) | F4 ouvre la page de la connexion ; G, ou « Gérer les connexions… », montre la liste | |
| 8.3 | Barre latérale, section « Connexions » | Les dossiers s'imbriquent, décalés à chaque niveau, et se replient ; un dossier sans connexion à montrer n'a pas de ligne | |
| 8.4 | Ouvrir la connexion de « Essai / Neuf », puis replier « Essai » | Le dossier replié s'allume | |

## 9. Écrans

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 9.1 | Écran à 150 % (Windows, Paramètres › Affichage) : la liste, une page, le menu d'un dossier | Rien de coupé, le menu reste dans la fenêtre, les boutons restent visibles | |
| 9.2 | Rétrécir Paramètres jusqu'à 720 × 420 | Tout reste atteignable en faisant défiler ; aucun bouton hors de vue | |
| 9.3 | En clair et en sombre | Comme la maquette ; noter tout écart | |
