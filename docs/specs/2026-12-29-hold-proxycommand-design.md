# Hold : suivre le `ProxyCommand` de `~/.ssh/config`

État : validée par le propriétaire le 2026-12-29. Complète [`2026-12-29-hold-bastions-design.md`](2026-12-29-hold-bastions-design.md), qui l'excluait.

## Pourquoi

Sur un PC d'entreprise, les bastions se joignent souvent à travers le proxy HTTP, par une ligne comme celle-ci :

```
Host bastion-*
    User alice
    IdentityFile ~/.ssh/id_bastion
    ProxyCommand "C:\Program Files\Git\mingw64\bin\connect.exe" -H proxy.exemple.lan:3128 %h %p
```

`ssh` passe. Hold ignore la ligne, tente une connexion directe et dit « injoignable ». Le but : **un hôte que `ssh` joint par son `ProxyCommand`, Hold le joint aussi**, bastion ou serveur SFTP, sans rien régler de plus dans Hold.

## Approches

| Approche | Pour | Contre |
|---|---|---|
| **A. Lancer le programme du `ProxyCommand`, comme `ssh`** | Marche avec tout programme ; rien à régler | Hold lance un programme écrit dans un fichier |
| B. Reconnaître `connect.exe -H` et parler au proxy soi-même | Aucun programme lancé | Ne marche que pour les formes reconnues |
| C. Passer par `HTTPS_PROXY`, comme S3 | Rien à lire dans `~/.ssh/config` | Ferait passer par le proxy des serveurs internes joints en direct aujourd'hui, et les couperait |

**A est proposée.**

## Règles

- **Où :** à l'ouverture de la connexion réseau (`hold_remote::ssh::dial`), donc pour un serveur SFTP sans bastion et pour un bastion. Derrière un bastion, le `ProxyCommand` du serveur final est ignoré : le bastion choisi l'emporte, comme `ssh -J`.
- **`ProxyJump` et `ProxyCommand` :** le premier des deux dans le fichier l'emporte, comme pour `ssh`. `ProxyCommand none` : connexion directe. `ProxyJump none` n'écarte pas un `ProxyCommand` écrit après lui.
- **Jamais de repli :** si le programme manque, s'arrête ou ne se lit pas, la connexion est refusée. Hold ne tente pas la connexion directe.
- **Remplacements :** `%h` (l'hôte, après `HostName`), `%p`, `%r`, `%n` et `%%`. Un autre `%` est refusé.
- **Le nom n'est pas résolu par le PC :** il est donné au programme tel quel.
- **Délai :** les 15 s actuelles comprennent le lancement du programme.
- **Fin :** le programme s'arrête avec la session et à la fermeture de Hold. Après « Annuler », il s'arrête quand la tentative en cours se termine, au plus tard au bout de son délai. Un programme qu'il aurait lui-même lancé n'est pas arrêté avec lui.
- **Terminal (Ctrl Alt T) :** rien à changer, `ssh.exe` suit la ligne lui-même.
- **Pas lus, comme aujourd'hui :** `Match` et `Include`.

## Sécurité

Hold lancera un programme nommé dans `~/.ssh/config` quand la personne ouvre ou teste une connexion.

- **Même confiance que `ssh` :** qui peut écrire dans ce fichier fait déjà lancer ce programme par `ssh`, Git et le terminal de Hold. Aucune question n'est donc posée.
- **Sans interpréteur de commandes :** le programme est lancé directement avec ses arguments, jamais par `cmd.exe`. Une ligne avec un tube ou une redirection est refusée.
- **Un nom d'hôte ne peut rien ajouter à la commande :** chaque remplacement reste dans son argument, et un hôte ou un utilisateur contenant des caractères spéciaux ou commençant par `-` est refusé (un utilisateur peut avoir des espaces, comme un compte Windows).
- **Rien n'est lancé sans geste :** ni en affichant les réglages, ni en tapant une adresse.
- **C'est dit :** le formulaire montre « Passe par connect.exe, selon ~/.ssh/config. »
- **Aucun secret** n'est donné au programme. Ni ses arguments ni sa sortie ne vont dans une trace : ils peuvent contenir un mot de passe de proxy.

## Messages

- « Le programme connect.exe, demandé par ~/.ssh/config, est introuvable. »
- « Le programme connect.exe, demandé par ~/.ssh/config, s'est arrêté avant la connexion. »
- « Le ProxyCommand de {nom} dans ~/.ssh/config n'est pas lisible. »

Pour un bastion, le message dit que c'est le bastion qui n'a pas été joint, comme aujourd'hui.

## Ce qui change pour ceux qui ont déjà un `ProxyCommand`

L'hôte était tenté en direct ; il passe maintenant par le programme. Les empreintes et les mots de passe retenus restent valables.

## Vérifications

- Tests : la lecture de la ligne (guillemets, espaces, `%`, ordre avec `ProxyJump`, `none`), les refus, et aucune connexion directe quand un `ProxyCommand` est écrit.
- Avec un petit programme de relais et les serveurs SSH des tests : serveur seul, bastion, programme absent, programme qui s'arrête, annulation, et aucun programme laissé derrière.
- Sous Windows, avant la version : un vrai bastion derrière un vrai proxy, par un programme de test sans fenêtre.
