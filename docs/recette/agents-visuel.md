# Recette du panneau Agents plus visuel

Spec : [`../specs/2026-12-25-hold-agents-visuel-design.md`](../specs/2026-12-25-hold-agents-visuel-design.md) (« Fini quand ») · Plan : [`../plans/2026-12-25-hold-agents-visuel.md`](../plans/2026-12-25-hold-agents-visuel.md), PR 5 · Maquette : [`../mockups/agents-visuel/index.html`](../mockups/agents-visuel/index.html) · Recette d'avant : [`2026-12-24-agents.md`](2026-12-24-agents.md).

Passage du 2026-12-25 par review-qa2, sur un build de développement, avec un vrai Claude Code. Les captures restent en local, hors git : `~/.cache/review-qa2-captures/recette-agents/` (les numéros ci-dessous sont ceux des fichiers).

## Le build

| | |
|---|---|
| Commit | `8317330`, soit `ecee8be` (PR 2, 3 et 4 et askedBy) fusionné avec main `2ce93fe`. Même arbre que main `9f49721` après la fusion de #87 (`git diff` vide) |
| Build | `tools/win/hold-build cargo build -p hold -p hold-mcp --features tauri/custom-protocol`, debug, avec le front embarqué (`pnpm --filter @hold/app build`). Miroir à part : `C:\Users\Desan\Workspace\hold-review-qa2` |
| Ce qui n'est pas le build installé | La spec demande « le Hold installé » ; ce passage utilise le Hold de développement (`dev.hold.app.dev`, réglages `Hold-dev`), pour laisser intact le Hold installé de la propriétaire, qui tournait. Aucun installeur n'a été essayé |
| PC, Windows | Windows 11, écran 3840 × 2160 à 100 % (96 dpi), clavier belge AZERTY |
| Claude Code | 2.1.358, dans WSL (Ubuntu), en `claude -p`. MCP : `hold-mcp.exe --dev --distro Ubuntu` de ce build seulement (`--strict-mcp-config`) |

## 1. Les gestes du « Fini quand »

| | Geste | Attendu | Vu |
|---|---|---|---|
| 1 | Avant tout agent | Pas d'indicateur | OK : aucun indicateur dans la barre de titre (01) |
| 2 | « Avec hold, quels sont mes lecteurs ? » | Il répond | OK : C:, D:, E: et `\\wsl.localhost` |
| 3 | « Avec hold, copie …/factures/facture-2023-01.txt dans …/copies » | Copié ; l'indicateur montre le logo Claude | OK : le fichier est dans `copies`. La barre de titre montre le logo Claude, sans mot (02) |
| 4 | Ouvrir le panneau | « Terminé 1 », l'action en gras, factures → copies, l'heure | OK : « Copier facture-2023-01.txt », factures → **copies**, « à l'instant », la pastille ✓, les icônes Montrer et Annuler (04) |
| 5 | « supprime définitivement …/jeter-1.txt », le client suit l'opération | « 1 demande » ; le groupe « À vous de répondre » en haut, en corail ; le chemin entier | OK : « 1 demande » en corail dans la barre de titre, « À vous de répondre 1 », C:\essai-qa2 en entier, « Répondre » corail plein, le point vert de l'agent connecté (13) |
| 6 | « Répondre » | La fenêtre porte le logo, nomme l'agent, montre le chemin entier | OK : « Supprimer définitivement jeter-1.txt ? », « **Claude Code** le demande. », `C:\essai-qa2\jeter-1.txt` (14) |
| 7 | « Refuser » | Le fichier reste, la ligne dit « refusé », Claude le dit | OK : le fichier est là, « refusé » et pastille ✕ (15). Claude : état `refused`, « The person said no in Hold: nothing was deleted » |
| 8 | « supprime définitivement …/jeter-2.txt », « Répondre », le bouton rouge | Le fichier est supprimé, et rien d'autre | OK : jeter-2.txt est parti, jeter-1.txt est resté. La ligne est en « Terminé », pastille ✓ (18). Claude : état `done` |
| 9 | Icône « Annuler » de la copie du geste 3 | La copie part, la ligne dit « annulé » | OK : `copies` ne contient plus que `pris.txt`, « annulé » et pastille ↶ (19) |
| 10 | « supprime définitivement le dossier …/vieux », « Répondre » | « dossier, avec tout ce qu'il contient » | OK : « Il partira avec tout ce qu'il contient », `C:\essai-qa2\vieux · dossier, avec tout ce qu'il contient` (22) |
| 11 | « Plus tard » | Le dossier est là, la demande attend | OK (23) |

Un client qui part sans attendre la réponse (premier `claude -p`, qui s'arrête aussitôt) voit sa demande retirée : la ligne passe à « arrêté », pastille ■ (12). C'est le comportement documenté (« Quand un agent part, ses questions sont retirées »).

## 2. Les noms que les clients annoncent (décision 6)

| Client | Nom annoncé | Ce que Hold montre | Vu |
|---|---|---|---|
| Claude Code 2.1.358 (WSL, `claude -p`) | reconnu comme Claude Code | Le logo Claude ; « Claude Code le demande » | OK : la décision 6 est confirmée pour Claude Code |
| Codex, Cursor | — | — | Pas essayés : ils ne sont pas installés pour ce passage |
| Claude Desktop (`claude-ai` ?) | — | — | Pas essayé : le point reste ouvert (voir « Pas vérifié ») |

Deux appels successifs du même Claude Code donnent un seul agent dans l'en-tête, sans numéro : c'est le même nom de client.

## 3. Sombre et clair, 1180 et 720 px

| | Thème, largeur | Vu |
|---|---|---|
| 12 | Sombre, 1180 | OK : demande, refusé, arrêté, fait, annulé (20) |
| 13 | Sombre, 720 | OK : l'indicateur se réduit au logo, au glyphe ? et au nombre, sans mot ; le panneau tient dans la largeur (21), et la fenêtre de demande aussi (22) |
| 14 | Clair, 1180 | OK : corail sur fond clair, ligne de demande teintée, « 1 demande » (25) |
| 15 | Clair, 720 | OK : panneau (26) et fenêtre de demande (27) |

L'état « En cours », avec sa barre d'avancement neutre, n'a pas été vu dans la vraie fenêtre : une copie de quelques octets finit avant la capture. Il est couvert par les rendus de `tools/render/` des PR 3 et 4.

## 4. Les logos à 100, 125 et 150 %

| | Taille | Vu |
|---|---|---|
| 16 | 100 % | Net (04, 13) |
| 17 | 125 % | Net (32) |
| 18 | 150 % | Net (31) |

Les tailles ont été changées par « Taille de l'interface » de Hold (`display.uiScale`), pas par l'échelle de Windows : changer l'échelle de l'écran aurait touché tout le bureau de la propriétaire. Les logos sont des SVG (`agentLogos.tsx`), donc dessinés à chaque taille. Un logo d'agent parti est gris, et redevient en couleur quand l'agent est connecté.

## 5. « Demande », jamais « question »

| | Où | Vu |
|---|---|---|
| 19 | Indicateur, en-têtes de groupe, fenêtre de demande | Oui : « 1 demande », « À vous de répondre », « Claude Code le demande » ; aucune « question » à l'écran |
| 20 | Le code des vues Agents | `question` ne reste que dans des identifiants et des noms de tests. `AgentsIndicator.test.tsx:142` vérifie qu'aucun texte affiché ou lu à voix haute ne le contient |

## Écarts et constats

1. **Le test de fumée attendait l'ancien panneau** (corrigé). `tools/smoke/agents.ps1` attendait encore le mot « Agents » (l. 302), « 1 question » (l. 331) et « déconnecté » dans le texte de l'en-tête (l. 500). Sur main `9f49721`, le test de release aurait échoué à ces trois étapes. Il est corrigé par `fix/smoke-agents-panel` (76b50fe, dev-front), que j'ai revu et accepté. Il reste à le voir passer dans la CI de release.
2. **Une suppression terminée ne montre plus le chemin entier.** La spec dit « Une suppression définitive montre toujours le chemin entier ». Le panneau ne le montre que pendant la demande (`AgentsPanel.tsx:173`, `whole={op.state === "approval"}`). Refusée, arrêtée ou faite, la ligne dit « essai-qa2 », avec le chemin entier en infobulle (15, 18). La maquette ne dessine que le cas de la demande. **Je recommande** d'afficher le chemin entier sur toutes les lignes de suppression définitive : c'est ce que dit la spec, et c'est sur ces lignes-là que la propriétaire vérifie après coup ce qui est parti. La correction tient en une ligne côté front.
3. **Ctrl Maj J n'ouvre pas le panneau dans ce build de debug.** Le clic sur l'indicateur l'ouvre, Échap le ferme, Ctrl Maj F3 et Ctrl Q passent. Seul Ctrl Maj J, envoyé par SendInput, ne fait rien, que le panneau soit ouvert ou fermé. Ctrl Maj J est le raccourci de la console des outils de développement de WebView2, et ce build de debug les active. La release les coupe, et le test de fumée y vérifie ce raccourci (« Ctrl Maj J opens the panel and closes it, no developer tools »). **Je recommande** de le confirmer sur l'installeur de release, au clavier, avant l'annonce.

## Pas vérifié

- Le Hold **installé** et son installeur : ce passage a utilisé un build de développement (voir « Le build »).
- Codex, Cursor et Claude Desktop : ils ne sont pas lancés ici, si bien que le point « claude-ai », qui donnerait à tort « Claude Code », reste ouvert.
- L'état « En cours » et sa barre neutre, dans la vraie fenêtre.
- L'échelle de Windows à 125 et 150 % : j'ai essayé par la taille de l'interface de Hold.
- Le lecteur d'écran.
- Ctrl Maj J au clavier sur un build de release.

Le dossier d'essai `C:\essai-qa2` est resté sur le disque : il est à supprimer à la main.
