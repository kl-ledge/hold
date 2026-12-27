# Formulaire SFTP de Paramètres › Connexions : complément en texte de ReglagesSftp

**Accepté par pilot-lead le 2026-12-27 à 18:59Z sans validation du propriétaire**, parce que ce complément reprend des
formes déjà validées et les décisions 165 et 167 de la spec, avec deux textes d'état courts dans le même registre ;
pilot-lead les signale au propriétaire dans son compte rendu. Question de dev-front2 `qitem-20261227185534-429be4bb8ead0c4b`
(PR 9), réponse `qitem-20261227185846-47acd491`. Ne pas modifier sans nouvel accord.

Complète `Reglages.dc.html` (scène `sftp` = `ReglagesSftp`, `ReglagesClair`) et la spec des sources distantes
(`docs/specs/2026-12-23-hold-sources-distantes-design.md`, l.158 et l.162, décisions 165 et 167). Textes mot pour mot,
avec l'apostrophe droite ' du code.

## Nouveau dans ce complément

1. **Empreinte de l'hôte encore inconnue** (l'hôte n'est pas dans `known_hosts`) : la ligne reste. Champ en lecture
   seule, « Pas encore vérifiée » en Geist 13 px, encre secondaire. Aide dessous, encre secondaire :
   « Vous la vérifierez à la première ouverture dans le volet. »
   (« Tester » ne pose pas la question : décision 167.) Un hôte que `ssh` a déjà mis dans `known_hosts` montre son
   empreinte, même si Hold ne l'a jamais ouvert.
2. **Date d'acceptation inconnue** : l'aide sous l'empreinte est « Lue dans C:\Users\moi\.ssh\known_hosts. ».
   « Acceptée le 23/12/2026, lue dans C:\Users\moi\.ssh\known_hosts. » reste quand Hold connaît la date.
3. **Nom proposé d'une nouvelle connexion SFTP** : l'hôte tel qu'écrit dans l'adresse, entier
   (`sftp://deploy@vps-prod.exemple.fr` → « vps-prod.exemple.fr » ; un nom de `~/.ssh/config` → ce nom), comme une
   connexion d'un jour (décision 165). Pas de raccourci à « vps-prod », qui pourrait confondre deux serveurs. Modifié à la
   main, le nom ne suit plus l'adresse.

## Repris des formes déjà dessinées

- **Mot de passe** : comme la scène `ftp`. Ligne « Mot de passe » (champ masqué), puis la case « Retenir le mot de passe
  dans le Gestionnaire d'identification de Windows », cochée par défaut, sans aide. Le champ peut rester vide : la
  fenêtre « Se connecter à vps-prod » le demande à la connexion.
- **Agent SSH** (par défaut) : pas de ligne « Clé », rien d'autre.
- Ordre des lignes : Authentification, (Clé | Mot de passe et sa case), Empreinte de l'hôte, (Nom), Groupe.
- **Nouvelle connexion** : comme la scène `nouvelle`. Titre « Nouvelle connexion » en italique, encre secondaire ;
  adresse vide avec le curseur et le bord corail, exemple en encre secondaire, Geist Mono : « sftp://utilisateur@serveur/dossier » ;
  aide de l'adresse de la scène `sftp` ; ligne « Nom » (Geist) avec « Proposé d'après l'adresse ; modifiable. » ;
  « Pas encore testée. » ; « Ouvrir dans le volet » grisé jusqu'à ce que « Créer » réussisse (06ad4dfe) ; « Créer ».
- **Polices** : chemin de la clé et empreinte en Geist Mono 12 px (l'empreinte en encre secondaire), comme la maquette.
