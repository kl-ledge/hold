# Barre latérale

Date : 2026-12-25 · État : **maquette validée par le propriétaire le 2026-12-25**. Les points marqués **(R)** ont été choisis en dessinant ou en écrivant ; ceux que la maquette montre sont validés avec elle.

Maquette, qui fait foi pour les textes, les mesures et les comportements : [`docs/mockups/barre-laterale/index.html`](../mockups/barre-laterale/index.html) (s'ouvre dans un navigateur, tout s'y clique).

## Intention

Le lot 1 avait retiré la barre latérale (45a2416), qui ne montrait que les lecteurs. Le propriétaire la veut de nouveau, avec les favoris et les lecteurs sous les yeux, « configurable et optionnelle », affichée par défaut, les connexions distantes étant une option d'affichage.

## Objectifs

- Ouvrir un favori, un dossier de Windows ou un lecteur d'un clic, dans le volet actif.
- Choisir ce qu'elle montre, l'ordre, le côté, la largeur ; la masquer.

## Hors du travail

- Glisser des fichiers vers la barre (le glisser-déposer est au lot 8).
- Les sources distantes elles-mêmes : la section Connexions arrive avec elles.
- Changer l'étoile, la puce du lecteur, Ctrl D, Alt F1 et Alt F2 : ils restent tels quels.

## À éviter

- Une barre qui prend le clavier aux volets : après un clic, il revient au volet.
- Deux sources de vérité : favoris, lecteurs et historique sont ceux que Hold a déjà.
- Un lecteur réseau muet qui fige ou retarde la barre.

## Approches

| | Approche | Pour | Contre |
|---|---|---|---|
| **A (validée)** | Une barre de sections, réglée sur place et dans Paramètres | Chacun garde ce qu'il veut | Une rubrique de plus |
| B | L'ancienne barre, lecteurs seuls, avec un interrupteur | Petit | Ni favoris ni choix : ce n'est pas la demande |
| C | Garder ouvertes les fenêtres des lecteurs et des favoris | Rien à dessiner | Elles couvrent les volets |

## Comportement

**Place.** Toute la hauteur entre la barre de titre et les touches de fonction, à gauche ou à droite ; la ligne de commande reste à la largeur des volets. 220 px, de 160 à 360 en tirant le bord ; un double-clic remet 220.

**Afficher.** Affichée par défaut, y compris après la mise à jour d'un `settings.json` qui n'en parle pas. Le bouton « Barre latérale », à gauche de « Deux volets », et Ctrl Maj B l'affichent ou la masquent ; Hold s'en souvient. La touche s'ajoute à `docs/shortcuts.md` et se change dans Raccourcis clavier.

**Sections**, dans cet ordre au départ :

| Section | Au départ | Contenu |
|---|---|---|
| Favoris | cochée | L'arborescence existante ; un groupe se déplie d'un clic, et Hold s'en souvient d'un lancement à l'autre (`unfolded`, écrit sur le groupe dans `favorites` : il le suit renommé ou déplacé). « + » au survol ajoute le dossier du volet actif |
| Dossiers | cochée | Dossiers connus de Windows, à leur vrai emplacement (OneDrive compris). Cochés : Bureau, Documents, Téléchargements ; au choix : Images, Musique, Vidéos |
| Lecteurs | cochée | Ceux de la fenêtre des lecteurs, avec l'espace libre : jauge et chiffres, chiffres, ou masqué |
| Récents | décochée | Les 5, 10 ou 15 derniers dossiers ouverts, sans doublon |
| Connexions | décochée | Les connexions enregistrées des [sources distantes](2026-12-23-hold-sources-distantes-design.md) : icône du type, nom, type ; celles sans groupe d'abord, puis chaque groupe, qu'un clic replie ; Hold s'en souvient d'un lancement à l'autre. « + » ouvre Paramètres › Connexions |

**Connexions** n'est proposée (section, menu, réglage) que lorsque Hold sait enregistrer une connexion. Avant, rien ne la montre : ni ligne grisée, ni annonce. La liste des sections doit seulement accepter un nouvel identifiant, et ignorer sans perte un identifiant inconnu.

**Ouvrir.** Clic : dans le volet actif (dans un nouvel onglet si le sien est verrouillé, comme les favoris). Ctrl clic ou clic du milieu : dans un nouvel onglet. Clic droit : Ouvrir, Ouvrir dans un nouvel onglet, Ouvrir dans l'autre volet (à deux volets), Ajouter aux favoris ou Retirer des favoris.

**Où l'on est.** Une seule ligne éclairée : la première dont le dossier est celui du volet actif, sinon son lecteur ou sa connexion.

**Régler sur place.** « ⋯ » au survol d'un titre, ou clic droit dans la barre : Monter, Descendre, les sections à cocher, changer de côté, masquer, « Tous les réglages… ». Un clic sur un titre replie la section ; Hold s'en souvient **(R)**.

**Paramètres › Barre latérale**, après « Volets et onglets » : afficher, côté, sections (cocher, glisser, Alt ↑ et Alt ↓), puis les réglages des sections cochées. Enregistrement immédiat, « Annuler » et « Rétablir cette rubrique » comme les autres rubriques ; la recherche de Paramètres trouve ces réglages.

**Fenêtre étroite.** Sous 800 px CSS (taille de l'interface comprise), la barre laisse la place aux volets sans changer le réglage. Le bouton l'ouvre par-dessus ; elle se referme après un choix, un clic dans un volet ou Échap **(R)**.

**Vides.** Aucun favori : « Aucun favori. « + » ajoute le dossier du volet actif. » Aucune section : « Aucune section choisie. Un clic droit ici en ajoute. »

**Accès.** Chaque ligne et le bord ont un nom pour les lecteurs d'écran ; Tab garde son rôle de changer de volet **(R)**.

## Laissé à l'équipe

La forme des réglages dans `settings.json` et l'instantané, le découpage en PR, les tests. Les règles d'`AGENTS.md` valent : l'état dans le processus Rust, ni disque ni réseau sur le fil de la fenêtre.

## Fini quand

- Tout ce que la maquette montre, sauf Connexions, marche dans la fenêtre, en sombre et en clair, à un et deux volets, sous 800 px et à une autre taille d'interface.
- Un `settings.json` d'avant s'ouvre sans perte, la barre affichée ; masquée, réglée, elle revient à l'identique après un redémarrage.
- Un lecteur réseau qui ne répond pas ne retarde ni la barre ni les volets.
- Quand les sources distantes sortent, la section Connexions vient avec elles.
