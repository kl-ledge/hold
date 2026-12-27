# Hold #15, PR 3 : le contrat SMB entre le back et le front

Ce que la PR 3 (`feat/remote-smb`, dev-back) expose dans l'instantané et les intentions de `hold-core`, et sur quoi
la PR 4 (`feat/remote-view`, dev-front) s'appuie. La spec `docs/specs/2026-12-23-hold-sources-distantes-design.md`
fait foi pour les textes : ils sont tous composés par `hold-core`, le front les montre tels quels. Les noms Rust sont
ceux du code ; dans l'instantané, ils passent en `camelCase` comme le reste.

Rien de ce qui suit ne contient de secret : un mot de passe ne va que du champ à son intention, jamais dans
l'instantané.

## 1. La fenêtre « Se connecter à nas » : le conflit de comptes

`AccountView` (dans `DialogView.account`, `kind: account`) gagne un champ :

```rust
/// Windows est déjà connecté à ce serveur avec un autre compte (ERROR_SESSION_CREDENTIAL_CONFLICT).
pub conflict: Option<AccountConflict>,

#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AccountConflict {
    /// L'accès est à Hold, ouvert avec `user` (« DEV\autre »).
    Hold { user: String },
    /// L'accès n'est pas à Hold ; `drive` (« Z: ») quand WNetGetConnection en trouve un sur ce serveur.
    Other { drive: Option<String> },
}
```

Dans l'instantané : `"conflict": {"kind": "hold", "user": "DEV\\autre"}` ou `{"kind": "other", "drive": "Z:"}`
(`"drive": null` sans lecteur).

Quand `conflict` est là, `hold-core` remplit la fenêtre pour le conflit, sans rien demander d'autre au front :

| | `hold` | `other` |
|---|---|---|
| `text` | « Hold est déjà connecté à nas avec DEV\autre. » | « Windows est déjà connecté à nas avec un autre compte (lecteur Z: ou un autre programme). Hold ne ferme pas cet accès. » ; sans lecteur, « (un lecteur réseau ou un autre programme) » |
| `button` | « Fermer cet accès et réessayer » | « Ouvrir avec le compte déjà connecté » (bouton par défaut) |
| `cancel` | « Annuler » | « Annuler » |

Les champs Utilisateur, Mot de passe et la case restent ceux de `account` (`user`, `remember`), comme la maquette
`SmbIdentifiants` ; le front peut les montrer en lecture seule pendant le conflit.

Intentions :

- `Core::account_conflict_accept(shown: u64, password: Password) -> Effects` : Entrée ou le bouton principal pendant
  un conflit. `password` est le contenu du champ Mot de passe, comme pour `account_submit` (l'état ne garde jamais
  le mot de passe) ; il ne sert que dans le cas `hold`.
  - `hold` : les autres onglets de ce serveur reviennent à un dossier local, puis le compte tapé est réessayé ; Hold
    ferme son accès d'abord, sauf s'il sert encore (une copie de ce serveur en cours : la fenêtre le redit). La
    fenêtre reste, `busy` le dit.
  - `other` : la fenêtre se ferme et l'onglet relit avec le compte déjà connecté.
  - Rien pour une fenêtre remplacée depuis (`shown` différent), comme `account_submit`.
- Annuler et Échap gardent `account_cancel` (déjà là).
- `account_submit` ne change pas.

## 2. Les étapes de la connexion à un serveur

`TabView` gagne :

```rust
/// Un serveur est joint pour ce dossier : la sonde, les identifiants, la liste des partages (SMB), ou la session attendue.
pub connecting: Option<ConnectingView>,

pub struct ConnectingView {
    /// « Connexion à srv.exemple.lan… »
    pub title: String,
    /// `\\srv.exemple.lan\depot`, en Geist Mono.
    pub target: String,
    /// « Sonde du serveur », « Windows demande des identifiants », « Lecture des partages » ; `None` avant la
    /// première.
    pub step: Option<String>,
    /// La connexion dont la session est attendue, pour « Annuler » (`remote_cancel(id)`) ; `None` sur un serveur
    /// SMB, où Annuler est Retour (`Action::Back`, qui quitte le dossier et son listage) : pas d'intention nouvelle.
    pub connection: Option<ConnectionId>,
}
```

Comme le champ `connecting` du volet dans la maquette `Distant` (scène `smbCred`) : le volet le montre **dès 300 ms** après son apparition (le
front tient le délai, comme pour `SessionState::Connecting`) ; « Windows demande des identifiants » accompagne la
fenêtre « Se connecter à nas ». Absent (champ omis dans l'instantané) dès que le dossier s'ouvre ou est refusé.

Le même champ sert aux onglets qui attendent leur session SFTP, FTP ou S3 : titre, adresse et étape de la session
(les textes de `SessionView`), tant qu'elle est en connexion. Les étapes SMB viennent du listage
(`hold-win` → `ListingSink::step` → `Core::on_step`).

## 3. Supprimer une connexion SMB : « Oublier aussi… »

- `Core::connection_delete_forget(id) -> Option<String>` : le libellé de la case de la confirmation, décochée par
  défaut, « Oublier aussi le mot de passe de nas retenu par Windows » ; `None` pour une connexion qui n'est pas SMB
  avec « Un autre compte » (pas de case).
- `Core::connection_delete(id, forget: bool)` : `forget` efface l'identifiant Windows du serveur (cible le nom du
  serveur). La question (`connection_delete_question`) ne change pas.

C'est le seul changement de signature : l'appel de la commande Tauri passe `forget` (faux tant que la case n'existe
pas).

## 4. « connectée · anciens réglages »

`SessionView` (dans `connections.sessions`) gagne :

```rust
/// La session tourne avec des réglages qu'« Appliquer » a changés depuis (décision 49) : la fenêtre des lecteurs
/// montre « connectée · anciens réglages ».
pub old_settings: bool,
```

Vrai dès qu'un changement qui touche la session a été appliqué pendant qu'elle était en connexion, ouverte, lente ou
perdue ; faux à nouveau quand la session se ferme. Le libellé « connectée · anciens réglages » est celui de la spec
(ligne « Appliquer sur une connexion ouverte ») ; le front le compose avec l'état comme pour « connectée ».

## 4 bis. Le mot de passe tapé dans le formulaire : `connection_remember`

`Core::connection_remember(id, secret: Secret) -> Effects` garde le mot de passe tapé avec « Retenir » cochée, à
« Créer » (après `connection_create`) comme à « Appliquer » :
- SMB avec « Un autre compte » : l'identifiant Windows **du serveur** pour l'utilisateur de la connexion
  (`SecretStore::keep_server`, `CRED_TYPE_DOMAIN_PASSWORD`, décision 17), jamais une cible `Hold/<id>` ;
- les autres types : la cible `Hold/<id>/<slot>` de la connexion, comme `connection_create(draft, Some(secret))` ;
- rien pour un mot de passe vide, SMB avec « Mon compte Windows » ou sans utilisateur, ou une connexion supprimée.

Un refus de Windows ne bloque pas : la ligne d'alerte dit « Le mot de passe de nas n'a pas pu être retenu par
Windows : Windows a répondu … ». La PR 5 l'appelle depuis `connection_create_form` et `connection_apply_form`.

## 5. Ce qui ne demande rien de nouveau au front

- **Le refus d'un second compte sur le même serveur** : `connection_create` et `connection_apply` rendent un
  `BookError` dont le texte va sous les champs, comme les autres refus : « \\nas a déjà une connexion avec NAS\jdupont :
  Windows n'accepte qu'un compte par serveur. »
- **Une copie vers un partage jamais ouvert** ouvre la même fenêtre « Se connecter à nas » (même `AccountView`) ; la
  copie part une fois le compte pris, ou s'arrête avec Annuler, sans message. L'onglet d'où elle part n'attend rien :
  pas de `connecting` pour lui.
- **Les champs SMB** du formulaire (`share`, `account`, `user`, `letter`) existent déjà dans
  `ConnectionSettings::Smb` (PR 2).
- **Inerte** : SMB n'entre pas dans `offered_kinds` dans la PR 3 ; rien ne s'affiche sans la PR 4.

## Où regarder

- `crates/hold-core/src/ops/view.rs` (`AccountView`), `crates/hold-core/src/snapshot.rs` (`TabView`),
  `crates/hold-core/src/state/accounts.rs`, `state/connections.rs`, `state/sessions.rs` (`SessionView`).
- Les fixtures de l'instantané sont régénérées avec chaque champ ajouté.
