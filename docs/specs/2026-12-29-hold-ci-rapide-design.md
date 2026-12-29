# Une CI plus courte et moins répétitive

Validé par le propriétaire le 2026-12-29.

## Pourquoi

De la PR à la release publiée, les mêmes fichiers sont compilés et testés jusqu'à trois fois. Mesures des 28 et 29 décembre 2026 :

| Étape | Durée | Cause |
|---|---|---|
| PR | 11 à 15 min | tests Windows : 8 min de compilation des crates de Hold, 4 min d'exécution |
| `main` après le merge | 9 à 15 min | les mêmes tests ; pour `CI Windows`, 8 des 11 dernières PR avaient déjà testé le même arbre |
| PR de release | 25 min | 176 crates compilées deux fois : `hold-mcp` et `hold-s3`, puis l'application |
| tag | 15 à 17 min | l'installeur que la PR de release a testé est recompilé |

Le cache Rust dépasse les 10 Go du dépôt, car chaque PR y écrit le sien.

## Buts et limites

- Raccourcir l'attente et supprimer les copies dans les workflows.
- Aucun test ne disparaît : un arbre est testé une fois au lieu de deux. Au moindre doute (GitHub ne répond pas, preuve absente), les tests tournent.
- La clé de signature reste séparée du jeton qui peut écrire.

## Approches

- **Réutiliser ce qui est déjà prouvé (retenue).** `pr-proof.mjs` sait déjà dire qu'une PR a testé l'arbre d'un commit.
- Factoriser le YAML seulement : sans risque, mais presque aucun gain de temps.
- Des runners plus gros : payants, et le travail répété resterait.

## Première PR

1. **`main` ne reteste pas un arbre prouvé** (`tools/release/main-tested.mjs`), sauf si le merge change ce dont dépend la clé du cache Rust. Un run hebdomadaire de `main` couvre une nouvelle version de Rust et les nouveaux avis de sécurité.
2. **Seul `main` écrit le cache Rust.** Une PR qui change des dépendances les recompile donc à chaque push.
3. **Une action commune**, `.github/actions/setup`, prépare les outils. `cargo fmt` ne tourne que sous Linux.

`build-windows.yml` et `release.yml` ne changent pas ici : la seconde PR les refait.

## Seconde PR

1. **Le tag publie l'installeur testé par la PR de release**, signé à ce moment-là, sans le recompiler. Sans preuve, rien n'est publié, comme aujourd'hui.
2. **`hold.exe` et ses deux outils sont compilés en parallèle**, sur deux runners. Une compilation commune a été écartée : cargo y réunit les options des dépendances, et `hold-s3.exe` se mettrait à lire le proxy système de Windows (`client-proxy-system` de `hyper-util`), ce qu'il ne fait pas aujourd'hui.
3. **`pnpm release-merge`** refuse de fusionner une PR de release dont l'arbre fusionné n'a pas été testé. C'est une commande, pas un verrou : le bouton de GitHub reste possible tant que la règle de `main` est désactivée.

## Troisième PR

**Les tests de la CI ne compilent plus `hold-core` et `hold-win` en mode optimisé** (`.github/cargo-tests.toml`). Sous Windows, avec le cache : 132 s de compilation au lieu de 339 s, et des tests aussi longs (239 s et 230 s). `opt-level = 1` ne gagne rien (393 s), un autre linker (`rust-lld`) non plus. Le développement local et la release gardent leurs réglages.
