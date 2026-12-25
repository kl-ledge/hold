# Panneau Agents plus visuel

Date : 2026-12-25 · État : **maquette validée par le propriétaire le 2026-12-25, version « par urgence »**. Les points marqués **(R)** ont été choisis en dessinant ou en écrivant ; ceux que la maquette montre sont validés avec elle.

Maquette, qui fait foi pour les textes et l'aspect : [`docs/mockups/agents-visuel/index.html`](../mockups/agents-visuel/index.html) (s'ouvre dans un navigateur ; la version « Écartée : par agent » n'y reste que pour mémoire). Elle remplace l'aspect du panneau et de l'indicateur de [`agents/`](../mockups/agents/) ; le reste de [la spec des agents](2026-12-24-hold-agents-design.md) tient toujours.

## Intention

Le propriétaire veut un panneau « plus visuel : logo du harnais au lieu du nom, et rendre plus claire l'information ». Aujourd'hui tout y est du texte de même poids.

## Ce qui change

- **Trois groupes**, dans cet ordre, tous agents mêlés : « À vous de répondre », « En cours » (ce qui attend son tour compris), « Terminé », avec leur nombre. Un groupe vide ne s'affiche pas.
- **Le logo de l'agent** remplace son nom : Claude, Codex, Cursor, OMP. Le nom reste en infobulle et pour les lecteurs d'écran. Un agent sans logo connu a ses initiales, et son nom écrit sur ses lignes. Une deuxième session du même agent porte son numéro.
- **L'état** est une pastille sur le logo : un dessin par état, jamais la couleur seule.
- **L'action** en gras ; dessous, le départ et l'arrivée avec l'icône de dossier et une flèche, le nom du dossier seul et le chemin entier en infobulle. **Une suppression définitive montre toujours le chemin entier.**
- **Le corail** est réservé, dans le panneau, à ce qui attend une réponse ; la barre d'avancement est neutre.
- **Terminé** : l'heure relative après les dossiers ; « Montrer » et « Annuler » en icônes, avec infobulle et nom accessible.
- **En tête**, les agents venus, avec un point vert pour ceux qui sont connectés.
- **L'indicateur** de la barre de titre montre les logos des agents concernés à la place du robot.
- **La fenêtre de suppression définitive** porte le logo de l'agent. Ses choix et ses protections ne changent pas : la maquette la résume, elle ne retire rien de ce qu'elle affiche aujourd'hui **(R)**.
- **« Demande » remplace « question »** dans tous les textes affichés du panneau, de l'indicateur, de son infobulle et de ce qui est lu à voix haute : « 1 demande », « 2 demandes attendent votre réponse ».

## Ce que cela demande

- L'état publié donne, pour chaque opération, l'action, le départ, l'arrivée et l'heure de fin à part ; aujourd'hui, `AgentOpView.title` est une phrase déjà écrite.
- L'agent est reconnu d'après le nom que son client MCP annonce ; vérifier les noms réels de chaque client, un nom inconnu donne les initiales.
- Logos : ceux de Ledge (`packages/ui/src/logos/providers.ts`, tracés de `@lobehub/icons-static-svg`, MIT, et le π d'OMP), avec leur mention de licence.

## Ne change pas

Les accords, les touches du clavier et leur départ sur la première demande, la protection contre un clic destiné à une ligne qui a bougé, « Détails » des erreurs replié par défaut (la maquette le dessine ouvert) **(R)**, les 100 dernières opérations, la fenêtre étroite sous 800 px (à dessiner avec les logos **(R)**).

## Approches

| | Approche | Pour | Contre |
|---|---|---|---|
| **A (choisie par le propriétaire)** | Par urgence | Ce qui attend est toujours en haut, même à plusieurs agents | Le travail d'un agent est réparti |
| B | Par agent, un grand logo à gauche | Proche du panneau actuel | La demande d'un deuxième agent peut être plus bas |

## Fini quand

- Le panneau et l'indicateur ont l'aspect de la maquette A, en sombre et en clair, à 1180 et 720 px, avec chacun des états.
- Aucun texte affiché du panneau ne dit plus « question » ; clavier et lecteur d'écran font ce qu'ils faisaient.
- Essayé sur le Hold installé avec un vrai Claude Code : une copie, une suppression définitive refusée puis autorisée, une annulation.
