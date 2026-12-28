# Paramètres › Connexions sans aucune connexion (PR 5, question M6)

**Validée par le propriétaire le 2026-12-28** (via coord, `qitem-20261228064814-823879eecfa6fd89`). Proposition de design-ux, 2026-12-27, pour `qitem-20261227233804-1058320270fb9f95`
(pilot-lead ; questions de dev-front `qitem-20261227233643-d61fb211ac16f954`). Ni `Reglages.dc.html` ni la spec ne
dessinent cet état.

Dessiné à partir de `Reglages.dc.html` (scène `type`), sans le modifier. « Importer depuis Total Commander » n'y figure
pas : il a été abandonné le 2026-12-25.

## Proposition

**A. Le choix du type s'ouvre tout seul** (`vide-a-choix-du-type`). Quand aucune connexion n'existe, Paramètres ›
Connexions s'ouvre sur l'étape du type, comme après un clic sur « Nouvelle connexion » :
- dans la liste, seulement le brouillon « Nouvelle connexion », en italique, « type à choisir », sans en-tête de
  groupe, puisqu'il n'y a pas encore de groupe ;
- la carte 1 (Partage SMB) a le focus ; 1, 2, 3 ou 4 ou un clic la choisit, comme dans la scène `type` ;
- en bas : « Choisissez un type : 1, 2, 3 ou 4, ou un clic. », « Annuler », « Continuer ». Ni « Tester » ni
  « Ouvrir dans le volet » : ils viennent avec le formulaire.

**B. Après « Annuler »** (ou Échap), ou après la suppression de la dernière connexion (`vide-b-apres-annuler`) :
- liste : « Aucune connexion enregistrée. » en encre secondaire, 12 px ;
- à droite : « Aucune connexion » (16 px, 600), puis « Une connexion garde un serveur, son compte et son dossier de
  départ. Elle s'ouvre ensuite sous la puce du lecteur (Alt F1, Alt F2). », puis un bouton « Nouvelle connexion » (fond
  `raise`) qui ramène à A, puis la phrase déjà validée « Pour ouvrir un serveur une seule fois, tapez son adresse dans
  la ligne du chemin du volet : rien n'est enregistré. » ;
- pas de barre du bas : rien à tester ni à appliquer.

Clavier : Entrée sur le bouton « Nouvelle connexion » de B ouvre A ; le focus arrive sur ce bouton quand on entre
dans la section avec B.

**Pourquoi A d'abord.** Le premier geste utile est de choisir un type. Une page vide avec un bouton ajoute un clic
sans rien apprendre de plus, puisque la phrase sous le titre « Connexions » dit déjà ce qu'est une connexion. B
n'existe que pour qu'« Annuler » ait un endroit où revenir.

## Décision du propriétaire (2026-12-28)

A à l'ouverture, B après « Annuler », comme proposé.

## Aussi dans les captures : refus de « Tester » en SMB (M1, déjà tranché)

`smb-tester-refuse` (et son zoom) montre la phrase validée de la spec, l.133, sans ses boutons, en corail à la place
de l'état du test : « Hold est déjà connecté à nas avec NAS\admin. »

## Refaire les captures

```
node render.cjs <polices de Hold : apps/hold/dist/assets>
```

Il faut Playwright (`NODE_PATH` vers un `node_modules` qui l'a).
