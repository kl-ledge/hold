# Hold : suivre le `ProxyCommand` — plan

Spec : [`2026-12-29-hold-proxycommand-design.md`](../specs/2026-12-29-hold-proxycommand-design.md), validée le 2026-12-29. Réalisé dans une session, relu à la fin par un relecteur neuf.

1. **Lire** (`hold-core`, `remote/ssh_config.rs` et `remote/proxy_command.rs`) : la ligne brute, le premier de `ProxyJump` et `ProxyCommand` l'emporte ; découpage en programme et arguments, remplacements, refus. Trois refus et leurs messages, pour un serveur et pour un bastion.
2. **Lancer** (`hold-remote`, `ssh.rs`) : `dial` rend le flux du programme ou la connexion TCP ; le programme s'arrête avec la session. Tests avec un vrai programme de relais et les serveurs SSH des tests.
3. **Montrer** (`RouteView.program`, formulaires de connexion et de bastion) : « Passe par connect.exe, selon ~/.ssh/config. »
4. **Documents** : ADR 0008, spec des bastions, CHANGELOG, recette.
5. **Vérifier** : toutes les suites, puis sous Windows un vrai bastion derrière un vrai proxy, sans fenêtre.
