# Fenêtre Certificat : un serveur joint par une adresse IP que le certificat ne nomme pas

**Validée par le propriétaire le 2026-12-28** (via coord, `qitem-20261228064814-823879eecfa6fd89`). Proposition de design-ux, 2026-12-28, pour `qitem-20261228002106-87dff82567d024e5`
(pilot-lead ; question de hold-pc, `feat/remote-tls-ip` 509cba13).

Dessiné à partir de `Distant.dc.html` (scène `certificat`), sans le modifier : seule la fenêtre change. Dans les
captures, la connexion `ovh-perso` des maquettes validées vise un serveur dont l'adresse est 192.0.2.99.

## Ce que la maquette validée tranche déjà

- La ligne « Nom » du cadre dit pour qui le certificat est émis. En corail quand c'est la raison du refus, comme
  « Valide » l'est pour un certificat expiré.
- La raison s'écrit « émis pour … » (spec, l.379, « Certificats TLS »).

Elle ne dessine qu'un seul nom. Plusieurs noms, et les adresses IP, ne sont pas tranchés : c'est ce que propose cette
fiche.

## Proposition

1. **« Nom » liste tous les noms du certificat** : les noms d'hôte, puis les adresses IP, dans l'ordre du certificat,
   séparés par des virgules, en Geist Mono 12 px. La ligne passe à la ligne si elle est longue. Le cadre ne tronque
   rien, pour qu'on puisse vérifier.
2. **La raison les nomme aussi** : « Le certificat est émis pour srv.exemple.lan et 192.0.2.10, pas pour 192.0.2.99. »
   Au-delà de trois noms, les trois premiers, puis « et N autres » :
   « … émis pour srv.exemple.lan, www.exemple.lan, 192.0.2.10 et 2 autres, pas pour 192.0.2.99. »
   La suite reste celle de la maquette validée : « Hold ne s'est pas connecté, et ne passe jamais en FTP sans
   chiffrement à votre place. »
3. Le titre nomme le serveur tel qu'il a été joint : « Le certificat de 192.0.2.99 n'est pas valide ».
4. Rien d'autre ne change : « Valide », l'empreinte, le texte de confiance, les boutons.

**Pourquoi.** Sans les adresses IP, la fenêtre dirait « émis pour srv.exemple.lan » alors que le certificat couvre
aussi 192.0.2.10. On croirait qu'il ne marche qu'avec un nom, alors qu'il suffit peut-être de taper la bonne
adresse. Les noms sont ce que l'utilisateur compare à ce qu'il a tapé.

## Décision du propriétaire (2026-12-28)

Validée comme proposée, avec cette règle (précision de hold-pc) :
- « Tous les noms » veut dire les noms alternatifs du certificat (SAN) : les noms d'hôte, puis les adresses IP.
- Le nom commun (CN) ne compte que si le certificat n'a **aucun** SAN, comme le fait la vérification.
- Exemple : SAN `IP:192.0.2.20` et CN `ip.exemple.lan`, joint par `ip.exemple.lan` : « Le certificat est émis pour
  192.0.2.20, pas pour ip.exemple.lan. »

## Deux cas précisés, validés par le propriétaire (2026-12-28)

Relevés par hold-pc sur `feat/remote-tls-ip` (pilot-lead, `qitem-20261228071330-64975ceb897b55cf`). Sans
nouvelle capture : seuls des textes changent.

- **Quatre noms** : le texte s'accorde au singulier, « … émis pour srv.exemple.lan, www.exemple.lan, 192.0.2.10
  et 1 autre, pas pour 192.0.2.99. » La règle des trois premiers noms ne change pas.
- **Noms illisibles** (Hold ne lit pas les noms du certificat, mais la vérification refuse le nom) :
  - la raison est « Le certificat n'est pas émis pour 192.0.2.99. », puis la suite habituelle, « Hold ne s'est pas
    connecté, et ne passe jamais en FTP sans chiffrement à votre place. » ;
  - la ligne « Nom » reste et dit « Noms illisibles », en Geist 12 px, encre secondaire, pas en mono : ce n'est pas
    un nom. Ni absente (le cadre sauterait), ni vide (on croirait à un défaut d'affichage) ;
  - le reste ne change pas : le titre, « Valide », l'empreinte, le texte de confiance et les boutons.

## Captures (`captures/`, sombre et clair)

| Capture | Ce qu'elle montre |
|---|---|
| `certificat-ip` | Un nom d'hôte et une adresse IP. |
| `certificat-ip-beaucoup` | Cinq noms : « Nom » passe sur deux lignes, la raison s'arrête à trois. |

Chaque capture existe aussi en `zoom-…`, sur la fenêtre seule.

## Refaire les captures

```
node render.cjs <polices de Hold : apps/hold/dist/assets>
```
