# Agents : tester une archive, lire et poser des étiquettes

Deux petits outils de plus, `test_archive` et `tags`. Suite de [comparer et doublons](2026-12-29-hold-agents-comparer-doublons-design.md) ; les règles de [Hold pour les agents](2026-12-24-hold-agents-design.md) restent.

## `test_archive`

- `archive`, une seule par appel : la réponse ne parle que d'elle, et une archive verrouillée ou vide ne se cache pas derrière les autres. Lit tout et compare avec ce qui a été compressé, comme Alt Maj F9. Une opération comme les autres, au panneau « Agents » ; rien à annuler.
- Donne le nombre de fichiers lus, et nomme ceux qui sont abîmés.
- **Sans erreur ne veut pas toujours dire prouvé.** Un format sans somme de contrôle, une archive qui ne dit pas où elle finit, qui n'a aucun fichier, ou dont des éléments ne sont pas lus (liens, noms que Windows refuse) : la réponse le dit par un état à part, pour que l'agent ne mette pas les originaux à la corbeille sur cette foi.
- Une archive à mot de passe échoue. Une archive en ligne seulement est refusée : la tester la téléchargerait.

## `tags`

Six couleurs, que la personne peut nommer autrement (« Rouge » devient « À relire »).

- **Lire** : les noms des couleurs, puis les éléments étiquetés parmi `paths`, sous `under`, ou partout ; `colors` n'en garde que certaines. 200 par réponse, la suite sur demande. Un élément disparu depuis est marqué.
- **Changer** : `paths` avec `add` et `remove`, 200 éléments au plus. Seules ces couleurs changent. Un élément absent du disque ou dans une archive : refus, et rien ne change.
- La réponse donne les étiquettes d'avant : tous les éléments donnés qui en avaient, changés ou non, avec leurs couleurs. Les autres n'en avaient aucune.
- L'agent ne renomme pas les couleurs.

| | L'agent peut | Pour | Contre |
|---|---|---|---|
| A | Lire seulement | Aucun risque | « Marque en rouge les factures à vérifier » est impossible |
| **B, choisie par le propriétaire** | Lire, ajouter, retirer | Simple, et les pastilles se voient | Pas d'« Annuler » au panneau |
| C | Comme B, avec une ligne et « Annuler » au panneau | Traçable | Une étiquette n'est pas une opération dans Hold |

Limite : dans WSL, `a` et `A` partagent leurs étiquettes ; Hold les range sans la casse.

`PROTOCOL` reste à 4 : la 0.13.0 publiée a le 3.
