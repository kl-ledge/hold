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

- au moins deux connexions dans un même groupe, et une connexion sans groupe ;
- une connexion SFTP par mot de passe avec « Retenir » cochée, ouverte une fois ;
- si possible, un bastion déjà réglé et une connexion qui passe par lui.

Noter leurs noms, leurs groupes et leur ordre. Faire une copie de `%APPDATA%\Hold\settings.json`.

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
| 2.1 | Ctrl , | Les rubriques sont rangées par familles : Général, puis Apparence, Fichiers, Réseau, Clavier, Hold ; chacune a son icône ; « Modifications non renvoyées » se lit en entier | |
| 2.2 | ↑ ↓ dans la colonne des rubriques, puis Ctrl Tab | On passe de rubrique en rubrique dans l'ordre affiché, sans s'arrêter sur les titres de famille | |
| 2.3 | Ouvrir Affichage, Copies, Recherche et index | Chaque groupe est un bloc arrondi avec son titre au-dessus ; la commande est à droite de son libellé ; une liste ou un éditeur prend toute la largeur sous le sien | |
| 2.4 | « Chercher un réglage » : taper « limite » | La recherche trouve le réglage comme avant | |

## 3. La liste des connexions

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 3.1 | Ouvrir Connexions | La liste prend toute la largeur : les onglets « Connexions · n » et « Bastions · n », le filtre, puis un bloc par dossier avec son chemin en titre ; les connexions sans dossier sont en premier | |
| 3.2 | ↑ ↓ sur les lignes, puis Entrée | Le curseur va d'une ligne à l'autre sans rien ouvrir ; Entrée ouvre la page de la connexion | |
| 3.3 | Alt ↑, Alt ↓ sur une ligne | La connexion monte ou descend dans son dossier | |
| 3.4 | Cliquer le nom d'un dossier, puis recliquer | Le bloc se replie, puis se déplie | |
| 3.5 | Ctrl F, taper le nom d'un dossier, puis celui d'un bastion | Seules les lignes qui correspondent restent, les dossiers repliés sont ouverts | |
| 3.6 | Taper un texte qui ne correspond à rien | « Aucune connexion ne correspond. » | |

## 4. Dossiers et sous-dossiers

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 4.1 | « Nouveau dossier » | Un dossier « Nouveau dossier » apparaît, son nom déjà en champ ; taper « Travail », Entrée | |
| 4.2 | Survoler le titre « Travail », « Sous-dossier », nommer « Documents » ; recommencer sur « Documents » avec « Production » | Le titre du dernier bloc se lit « Travail / Documents / Production » | |
| 4.3 | Créer deux dossiers de suite sans changer leur nom | Le second s'appelle « Nouveau dossier (2) » | |
| 4.4 | Renommer un dossier par son menu « … » : un nom vide, un nom avec `/`, un nom déjà pris au même endroit | « Indiquez un nom. », « Un nom de dossier ne peut pas contenir /. », « Un dossier porte déjà ce nom. » ; Échap rend le nom d'avant | |
| 4.5 | Renommer « Travail » en « Bureau » | Ses sous-dossiers et leurs connexions suivent | |
| 4.6 | Cliquer « Documents » dans un chemin ; puis clic droit sur un titre | Le même menu à chaque fois : « Nouveau sous-dossier », « Nouvelle connexion ici », « Renommer », « Déplacer vers… », « Supprimer le dossier » | |
| 4.7 | « Déplacer vers… » sur un dossier | La liste des destinations ne propose ni le dossier lui-même ni ses sous-dossiers ; « À la racine » le sort de tout dossier | |
| 4.8 | « Supprimer le dossier » sur un dossier qui contient des connexions et un sous-dossier | Aucune question ; aucune connexion perdue : elles et le sous-dossier remontent d'un niveau | |
| 4.9 | Fermer Hold, le relancer | Les dossiers, même vides, et l'ordre sont les mêmes | |

## 5. Glisser-déposer

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 5.1 | Glisser une connexion sur une ligne d'un autre dossier | La cible s'allume ; la connexion se place à cet endroit | |
| 5.2 | La glisser sur un bloc, puis sur un nom dans un chemin, puis en dehors de tout bloc | Elle va à la fin du dossier, puis dans le dossier parent, puis hors de tout dossier | |
| 5.3 | Glisser un dossier par son titre sur un autre dossier | Il y entre avec son contenu | |
| 5.4 | Glisser un dossier sur un de ses sous-dossiers | La cible ne s'allume pas et rien ne bouge | |

## 6. La page d'une connexion

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 6.1 | Ouvrir une connexion, puis « ‹ Connexions » | Deux blocs, « Serveur » et « Identification » ; au retour la liste est là où on l'avait laissée, le curseur sur la ligne | |
| 6.2 | « Nouvelle connexion » | Le choix du type d'abord ; 1 à 4 choisissent | |
| 6.3 | Dans « Dossier », choisir un dossier proposé, puis taper `Essai/Neuf` et « Appliquer » | La connexion y est rangée ; les dossiers absents sont créés | |
| 6.4 | Changer un champ, puis Échap | « Les changements de … ne sont pas appliqués. », « Rester » par défaut | |
| 6.5 | Changer un champ, puis « Annuler » | Retour à la liste sans question, rien n'est changé | |
| 6.6 | « Créer » une nouvelle connexion | La page reste, avec le résultat ; « Ouvrir dans le volet » devient actif | |
| 6.7 | « Supprimer… » sur une page | La question actuelle ; après confirmation, retour à la liste | |

## 7. Le champ « Bastion » et l'onglet « Bastions »

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 7.1 | Sur une connexion SFTP, champ « Bastion », taper `alice@bastion.exemple.fr` | La liste propose « Créer le bastion alice@bastion.exemple.fr » | |
| 7.2 | Entrée | Le bastion est créé et choisi ; dessous : « Hold passe par … » et « Nouveau bastion, avec l'agent SSH : il se règle dans l'onglet Bastions. » | |
| 7.3 | « Appliquer » (ou « Créer »), puis « Ouvrir dans le volet » | La connexion s'ouvre par le bastion | |
| 7.4 | Taper dans « Bastion » une adresse sans appuyer sur Entrée, puis « Tester » | Rien n'est envoyé ; le champ reprend le curseur : « Ce bastion n'existe pas encore : Entrée le crée. » | |
| 7.5 | Taper `rebond`, quitter le champ | « Aucun bastion de ce nom. Tapez utilisateur@serveur pour en créer un. » ; Échap rend le choix d'avant | |
| 7.6 | La croix du champ | La connexion redevient directe | |
| 7.7 | Onglet « Bastions », ouvrir celui créé | Sa page : régler sa clé, « Tester » ; « ‹ Bastions » revient à l'onglet | |

## 8. Ailleurs dans Hold

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 8.1 | Alt F1 | Le titre de chaque dossier est son chemin, « Travail / Documents » ; les chiffres 1 à 9 suivent l'ordre affiché | |
| 8.2 | F4 sur une connexion de cette fenêtre ; puis Alt F1 et G | La page de la connexion ; puis la liste | |
| 8.3 | Barre latérale | Les dossiers s'imbriquent, décalés à chaque niveau, et se replient ; un dossier sans connexion à montrer n'a pas de ligne | |
| 8.4 | Ouvrir une connexion d'un sous-dossier, replier son dossier parent | Le dossier replié s'allume | |

## 9. Écrans

| # | Geste | Ce qu'on doit voir | Résultat |
|---|---|---|---|
| 9.1 | Écran à 150 % (Windows, Paramètres › Affichage) : la liste, une page, le menu d'un dossier | Rien de coupé, le menu reste dans la fenêtre, les boutons restent visibles | |
| 9.2 | Rétrécir Paramètres jusqu'à 720 × 420 | Tout reste atteignable en faisant défiler ; aucun bouton hors de vue | |
| 9.3 | En clair et en sombre | Comme la maquette ; noter tout écart | |
