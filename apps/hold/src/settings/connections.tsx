import { useEffect, useLayoutEffect, useRef, useState, type DragEvent, type KeyboardEvent, type MutableRefObject, type ReactNode } from "react";
import { intents, settingsApply } from "../lib/ipc";
import { digitOf } from "../lib/keyboard";
import { ConnectionDeleteDialog } from "../views/ConnectionDeleteDialog";
import { keepFocus, tabWithin } from "../views/modalKeys";
import type { ConnectionsView, ConnectionView, FieldError, FormAnswer, FormField, RemoteKind, SettingsGo, Span } from "../lib/snapshot";
import { AddBastionDialog, BastionPane, BastionsSection, type BastionHandle } from "./bastions";
import { alertText, Mono } from "./formParts";
import { useRoute, ViaField } from "./via";
import {
  type Draft,
  filled,
  smbServer,
  sent,
  fromRust,
  blank,
  sftpKeptFor,
  sftpCompose,
  sftpMoved,
  smbName,
  s3Bucket,
  ftpName,
  sftpName,
  portRefusal,
  ftpAccountOf,
} from "./connectionDraft";
import { NEW_NAME, ConnectionForm } from "./connectionForm";

/** Section Connexions' lead (mockup `Reglages.dc.html`, without « Importer depuis Total Commander », abandoned on 2026-12-25). */
export const CONNECTIONS_LEAD =
  "Les serveurs que Hold ouvre comme des dossiers. Ils s’ouvrent sous la puce du lecteur (Alt F1, Alt F2) ; un partage \\\\serveur s’ouvre aussi sans connexion, en tapant son adresse.";

/** The same lead as shown: `\\serveur` in Geist Mono, as in the mockup (review-qa2 m4). */
export const CONNECTIONS_LEAD_SHOWN = (
  <>
    Les serveurs que Hold ouvre comme des dossiers. Ils s’ouvrent sous la puce du lecteur (Alt F1, Alt F2) ; un partage <Mono>{"\\\\serveur"}</Mono>{" "}
    s’ouvre aussi sans connexion, en tapant son adresse.
  </>
);

/** The kinds' cards at the type's step, in the spec's order: name, text, example (spec, « Créer une connexion »). */
const CARDS: readonly { kind: RemoteKind; name: string; text: string; ex: string }[] = [
  { kind: "smb", name: "Partage SMB", text: "Windows, NAS, Samba", ex: "\\\\nas\\photos" },
  { kind: "s3", name: "S3", text: "Amazon S3 ou service compatible", ex: "s3://photos-famille" },
  { kind: "sftp", name: "SFTP", text: "Fichiers par SSH", ex: "sftp://deploy@vps-prod.exemple.fr" },
  { kind: "ftp", name: "FTP", text: "FTP ou FTPS", ex: "ftps://ftp.exemple.fr" },
];

/**
 * The cards shown: only the kinds offered, numbered 1 to n in the spec's order (design-ux, qitem-20261227020706-bac8530d).
 * @param offered - The kinds offered.
 * @returns The cards with their key.
 */
export function cardsOf(offered: readonly RemoteKind[]) {
  return CARDS.filter((c) => offered.includes(c.kind)).map((c, i) => ({ ...c, key: String(i + 1) }));
}

/**
 * The bottom line at the type's step, following the keys shown (design-ux, qitem-20261227020706-bac8530d).
 * @param n - How many cards.
 * @returns « Choisissez un type : 1 ou un clic. », « … 1 ou 2, ou un clic. », « … 1, 2 ou 3, ou un clic. »…
 */
export function chooseText(n: number): string {
  const keys = Array.from({ length: n }, (_, i) => String(i + 1));
  if (keys.length <= 1) return `Choisissez un type : ${keys[0] ?? "1"} ou un clic.`;
  return `Choisissez un type : ${keys.slice(0, -1).join(", ")} ou ${keys[keys.length - 1]}, ou un clic.`;
}

/** The kind's word after the name in the list. */
const KIND_NAMES: Record<RemoteKind, string> = { smb: "SMB", sftp: "SFTP", ftp: "FTP", s3: "S3" };
/** The status before « Tester ». */
const NOT_TESTED = "Pas encore testée.";
/** Under the cards. */
/** Paramètres › Connexions without any connection, after « Annuler » (owner, mockup connexions-vide, B). */
const NONE_TITLE = "Aucune connexion";
const NONE_TEXT =
  "Une connexion garde un serveur, son compte et son dossier de départ. Elle s’ouvre ensuite sous la puce du lecteur (Alt F1, Alt F2).";
const NONE_LIST = "Aucune connexion enregistrée.";
const ONCE = "Pour ouvrir un serveur une seule fois, tapez son adresse dans la ligne du chemin du volet : rien n’est enregistré.";

/** What the right side shows. */
type Chosen = { kind: "saved"; id: string } | { kind: "bastion"; id: string } | { kind: "type" } | { kind: "new"; of: RemoteKind } | null;

/** A question over the window before leaving a form. */
interface Ask {
  title: string;
  /** « Appliquer » is offered (a saved connection changed). */
  apply: boolean;
  /** What to do once the form is left. */
  then: () => void;
}

/** What Paramètres asks of Connexions before leaving it: `true` when it asked first and will call `go` itself. */
export type LeaveGuard = (go: () => void) => boolean;

/**
 * Paramètres › Connexions (spec « Paramètres › Connexions », « Créer une connexion : le type d'abord »; mockups
 * `ReglagesType`, `ReglagesNouvelle`, `ReglagesSmb`; design-ux qitem-20261227012431-ba2ca17b and
 * qitem-20261227020406-cc6dd0e1): at left the list, « Nouvelle connexion », « Filtrer », the groups with their menu, rows
 * dragged or moved with Alt ↑ ↓; at right the chosen connection's form, or the type's choice for a new one; under it
 * « Tester » and its line, « Ouvrir dans le volet », « Annuler », « Appliquer » or « Créer ». Leaving a form changed asks
 * first; `guard` lets the window ask too (another section, the cross, Échap).
 * @param props - `connections` and `offered`, from the snapshot; `go`, where the drives' window asks to go; `locked`,
 * settings.json does not read; `openIn`, opens a connection in the files window's active tab (`null` when there is none);
 * `guard`, set to what the window asks before leaving; `close`, closes the window.
 * @returns The section's list and form.
 */
export function ConnectionsSection({
  connections,
  offered,
  go,
  locked,
  openIn,
  guard,
  close,
}: {
  connections: ConnectionsView;
  offered: readonly RemoteKind[];
  go: SettingsGo | null;
  locked: boolean;
  openIn: ((id: string) => void) | null;
  guard: MutableRefObject<LeaveGuard | null>;
  close: () => void;
}) {
  // without any connection, the type's step opens by itself (owner, mockup connexions-vide, A)
  const [chosen, setChosen] = useState<Chosen>(() =>
    connections.list[0] ? { kind: "saved", id: connections.list[0].id } : locked ? null : { kind: "type" },
  );
  const [draft, setDraft] = useState<Draft | null>(null);
  const [base, setBase] = useState<string>("");
  const [password, setPassword] = useState("");
  // each « show » of a saved connection reads its form again, even the one already chosen (F4 on it, review-qa2 M1)
  const [formSeq, setFormSeq] = useState(0);
  // the connection Rust has just created or duplicated, maybe not yet in the snapshot: not a removed one (review-qa2 M2)
  const [fresh, setFresh] = useState<string | null>(null);
  // « Créer » or « Appliquer » sent and not answered: a second click sends nothing (review-qa2 d2)
  const busy = useRef(false);
  // « Mon compte Windows » while Windows keeps another account's password for the server (owner, e91df7b6, A): that
  // account, and the box that forgets it at « Créer » or « Appliquer », unticked
  const [kept, setKept] = useState<string | null>(null);
  const [forgetServer, setForgetServer] = useState(false);
  const [refusals, setRefusals] = useState<FieldError[]>([]);
  // the result line of « Créer » / « Appliquer »: its text, and its pieces when Rust gives them (owner, e91df7b6, B)
  const [line, setLine] = useState<{ text: string; spans: Span[] | null } | null>(null);
  const [nameTouched, setNameTouched] = useState(false);
  const [filter, setFilter] = useState("");
  const [ask, setAsk] = useState<Ask | null>(null);
  const [deleting, setDeleting] = useState<{ id: string; text: string; forget: string | null } | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; group: string | null; full: boolean } | null>(null);
  const [editingGroup, setEditingGroup] = useState<string | null>(null);
  // the groups folded by a click on their title (the view's own: nothing is saved)
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const toggleGroup = (g: string) =>
    setFolded((f) => {
      const next = new Set(f);
      if (!next.delete(g)) next.add(g);
      return next;
    });
  const [hotCard, setHotCard] = useState<RemoteKind>(offered[0] ?? "smb");
  const cards = cardsOf(offered);
  const listRef = useRef<HTMLDivElement>(null);
  const cardsRef = useRef<HTMLDivElement>(null);
  const filterRef = useRef<HTMLInputElement>(null);

  const savedId = chosen?.kind === "saved" ? chosen.id : null;
  // the bastion at right, and what it holds when it is left; « Ajouter un bastion », and what asked for it
  const bastionId = chosen?.kind === "bastion" ? chosen.id : null;
  const bastion = connections.bastions.find((b) => b.id === bastionId) ?? null;
  const bastionForm = useRef<BastionHandle | null>(null);
  const [adding, setAdding] = useState<"field" | "section" | null>(null);
  const addBastionRef = useRef<HTMLButtonElement>(null);
  const focusAfter = useRef<string | null>(null);
  useEffect(() => {
    if (savedId === null || focusAfter.current !== savedId) return;
    focusAfter.current = null;
    listRef.current?.querySelector<HTMLElement>(`[data-id="${savedId}"]`)?.focus();
  }, [savedId]);
  const saved = savedId ? (connections.list.find((c) => c.id === savedId) ?? null) : null;
  const isNew = chosen?.kind === "new";
  const dirty = draft !== null && (isNew ? filled(draft, password) : shape(draft) !== base || password !== "" || forgetServer);
  // dots in « Mot de passe »: Windows keeps one for the account as saved (design-ux m-l), while share and user are those
  const saved0 = base && base !== "null" ? (JSON.parse(base) as Draft) : null;
  const keeps = draft?.windowsKeeps === true && saved0 !== null && draft.share === saved0.share && draft.user === saved0.user && password === "";
  // the account kept for the share's server, read again as the server changes; only under « Mon compte Windows »
  const keptFor = draft?.kind === "smb" && draft.account !== "other" ? smbServer(typeof draft.share === "string" ? draft.share : "") : "";
  useEffect(() => {
    let live = true;
    setKept(null);
    setForgetServer(false);
    if (keptFor && draft) {
      intents
        .connectionServerKept(sent(draft))
        .then((account) => live && setKept(account ?? null))
        .catch(() => undefined); // (none known: the box stays hidden)
    }
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- read again for another server only
  }, [keptFor, chosen]);

  // a saved connection's form, read from Rust each time it is chosen (never a secret)
  useEffect(() => {
    if (!savedId) return;
    let live = true;
    intents
      .connectionForm(savedId)
      .then((form) => {
        if (!live) return;
        const shown = form ? fromRust(form) : null;
        setDraft(shown);
        setBase(shown ? shape(shown) : "null");
      })
      .catch((error: unknown) => console.error("connection_form failed", error));
    return () => {
      live = false;
    };
  }, [savedId, formSeq]);
  if ((saved ?? bastion)?.id === fresh) setFresh(null);
  // a connection removed meanwhile (here, in the drives' window or in settings.json): its form goes, the first row is
  // chosen (review-qa m-e; what was typed in it could not be applied: Rust answers `gone`)
  const openId = savedId ?? bastionId;
  const removed = openId !== null && !saved && !bastion && fresh !== openId ? openId : null;
  const firstId = connections.list[0]?.id ?? null;
  useEffect(() => {
    // the last one removed: the page without any connection (mockup connexions-vide, B)
    if (removed !== null) show(firstId !== null ? { kind: "saved", id: firstId } : null);
  }, [removed, firstId]);

  /** Clears the form's state, then shows `next`. */
  const show = (next: Chosen) => {
    setChosen(next);
    setAdding(null);
    if (next?.kind === "saved") setFormSeq((n) => n + 1);
    setDraft(next?.kind === "new" ? blank(next.of) : null);
    setBase("");
    setPassword("");
    setRefusals([]);
    setLine(null);
    setNameTouched(false);
    send("connection_test_clear", intents.connectionTestClear());
  };

  /** Runs `then` once the form is left: asks first when it holds changes (spec, « Formulaire modifié et non appliqué »). */
  const leave = (then: () => void): boolean => {
    if (chosen?.kind === "new" && draft && filled(draft, password)) {
      setAsk({ title: "Abandonner la nouvelle connexion ?", apply: false, then });
      return true;
    }
    if (chosen?.kind === "saved" && dirty && saved) {
      setAsk({ title: `Les changements de ${saved.name} ne sont pas appliqués.`, apply: true, then });
      return true;
    }
    if (bastion && bastionForm.current?.dirty) {
      setAsk({ title: `Les changements de ${bastion.name} ne sont pas appliqués.`, apply: true, then });
      return true;
    }
    then();
    return false;
  };
  guard.current = (next) => leave(next);

  const startNew = () => leave(() => show({ kind: "type" }));
  const choose = (id: string) => {
    if (savedId === id) return;
    leave(() => show({ kind: "saved", id }));
  };

  const showFirst = () => show(connections.list[0] ? { kind: "saved", id: connections.list[0].id } : null);
  /** Shows connection `c`, the keyboard on its row, in sight even in a folded group or left out by « Filtrer ». */
  const showRow = (c: ConnectionView) => {
    focusAfter.current = c.id;
    setFilter("");
    if (c.group !== null && folded.has(c.group)) toggleGroup(c.group);
    show({ kind: "saved", id: c.id });
  };
  const foldBastions = (folded: boolean) => send("settings_apply", settingsApply({ key: "bastionsFolded", value: folded }));
  const openBastion = (id: string) => {
    if (bastionId === id) return;
    leave(() => {
      if (connections.bastionsFolded) foldBastions(false);
      show({ kind: "bastion", id });
    });
  };
  // « Passer par »: the bastion of an SFTP connection's form, and the way it goes
  const via = typeof draft?.bastion === "string" ? draft.bastion : null;
  const route = useRoute(
    draft?.kind === "sftp" ? sent(draft) : null,
    connections.bastions.some((b) => b.id === via),
  );
  const manageBastions = () => {
    const first = connections.bastions.find((b) => b.id === via) ?? connections.bastions[0];
    if (first) openBastion(first.id);
    else {
      if (connections.bastionsFolded) foldBastions(false);
      addBastionRef.current?.focus();
    }
  };
  // another way than the one saved: the password kept is not for it (Rust forgets it at « Appliquer »)
  const sftpSaved = saved0?.kind === "sftp" ? sftpKeptFor({ ...saved0, address: sftpCompose(saved0) }) : null;
  const goBy = (id: string | undefined) => draft && set(sftpMoved(draft, sftpSaved, { bastion: id }));
  const bastionAdded = (id: string) => {
    setAdding(null);
    if (adding === "field") goBy(id);
    else {
      setFresh(id);
      openBastion(id);
    }
  };

  // the drives' window: « Nouvelle connexion… » (N), « Gérer les connexions… » (G), F4 on a connection
  const goSeq = go?.seq ?? 0;
  useEffect(() => {
    if (!go) return;
    const to = go.to;
    const done = () => send("settings_went", intents.settingsWent(go.seq));
    if (to.kind === "new") leave(() => show({ kind: "type" }));
    else if (to.kind === "connection") leave(() => show({ kind: "saved", id: to.id }));
    done();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [goSeq]);

  // leaving the section (another section, Paramètres closed) closes the form, so its « Tester » line goes (decision 167,
  // review-qa M5): Rust keeps it until told
  useEffect(() => () => send("connection_test_clear", intents.connectionTestClear()), []);

  // at the type's step, the focus is on the cards (1 to 4 choose one, they do not go into « Filtrer »); without any
  // connection, on « Nouvelle connexion » (mockup connexions-vide, B)
  const none = chosen === null && connections.list.length === 0;
  const noneRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (chosen?.kind === "type") cardsRef.current?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
    else if (none) noneRef.current?.focus();
  }, [chosen?.kind, none]);

  const set = (patch: Draft) => {
    if (!draft) return;
    // from the draft as it is now, not as it was when `set` was made: a late answer (the bucket's region, the AWS
    // profiles) changes its own field and keeps what was typed meanwhile (review-qa M1, PR 11)
    const merged = (d: Draft): Draft => {
      const next = { ...d, ...patch };
      // « Nom » follows the address until it is typed in (design-ux, 5)
      if (isNew && !nameTouched && "share" in patch) next.name = smbName(String(patch.share));
      if (isNew && !nameTouched && "address" in patch)
        next.name = d.kind === "s3" ? s3Bucket(String(patch.address)) : (d.kind === "ftp" ? ftpName : sftpName)(String(patch.address));
      return next;
    };
    if ("access" in patch && patch.access !== "keys") setPassword(""); // (S3: only « Clés d’accès » sends a secret key)
    // a password typed is « Un autre compte »'s: « Mon compte Windows » sends none, so keeps none (review-qa2 d4)
    if ("account" in patch && patch.account !== "other") setPassword("");
    if ("auth" in patch && patch.auth !== "password") setPassword(""); // (SFTP: only « Mot de passe » sends one)
    if (patch.anonymous === true) setPassword(""); // (FTP: « Anonyme » sends none; unticked, the field comes back empty)
    setDraft((d) => d && merged(d));
    // (an FTP address holds Rust's host, port and user: its refusals go as it changes, « Indiquez un utilisateur. » as
    // « Anonyme » is ticked too)
    const fields: string[] = Object.keys(patch);
    if ((draft.kind === "ftp" || draft.kind === "sftp") && "address" in patch) fields.push("host", "port", "user");
    if ("anonymous" in patch) fields.push("user");
    setRefusals((r) => r.filter((e) => !fields.includes(e.field)));
    setLine(null);
    send("connection_test_clear", intents.connectionTestClear());
  };

  const passwordSent = () => {
    if (draft?.kind === "smb" && draft.account !== "other") return null;
    if (draft?.kind === "sftp" && draft.auth !== "password") return null;
    if (draft?.kind === "ftp" && draft.anonymous === true) return null; // (« Anonyme » sends none)
    if (draft?.kind === "s3" && draft.access !== "keys") return null;
    return password || null;
  };

  const answered = (answer: FormAnswer | null, then?: () => void) => {
    if (!answer) return;
    if (answer.gone) {
      showFirst();
      return;
    }
    if (answer.refusals.length > 0) {
      setRefusals(answer.refusals);
      return;
    }
    if (answer.id) {
      // created: its form, « Ouvrir dans le volet » active again (design-ux, 6)
      setFresh(answer.id);
      show({ kind: "saved", id: answer.id });
      // « Créé. », and what Windows keeps (decision of the owner, e91df7b6, B), when Rust says it
      setLine(answerLine(answer));
    } else if (draft) {
      setBase(shape(draft));
      setPassword("");
      if (forgetServer) {
        setForgetServer(false);
        setKept(null);
      }
      setLine(answerLine(answer));
    }
    then?.();
  };

  // a port out of range is refused here, nothing sent: Rust would keep its default in silence (recette 1.6)
  const portRefused = (d: Draft) => {
    const refused = portRefusal(d);
    if (refused) setRefusals([refused]);
    return refused !== null;
  };

  const submit = (then?: () => void) => {
    if (!draft || locked || busy.current) return;
    if (portRefused(draft)) return;
    const forget = forgetServer && kept !== null;
    const asked = isNew
      ? intents.connectionCreate(sent(draft), passwordSent(), forget)
      : savedId
        ? intents.connectionApply(savedId, sent(draft), passwordSent(), forget)
        : null;
    if (!asked) return;
    busy.current = true;
    asked
      .then((a) => answered(a, then))
      .catch((error: unknown) => console.error(isNew ? "connection_create failed" : "connection_apply failed", error))
      .finally(() => {
        busy.current = false;
      });
  };

  const cancel = () => {
    if (chosen?.kind === "type") {
      // Échap or Annuler at the type's step takes the new row away, without asking
      showFirst();
    } else if (isNew && draft) {
      const back = () => show({ kind: "type" });
      if (filled(draft, password)) setAsk({ title: "Abandonner les champs remplis ?", apply: false, then: back });
      else back();
    } else if (savedId) {
      // Annuler: the form as saved
      // (with what Rust gave to read only: the dots, the host key)
      const readOnly = draft ? { windowsKeeps: draft.windowsKeeps, hostKey: draft.hostKey, keeps: draft.keeps } : {};
      setDraft({ ...fromRust(JSON.parse(base) as Draft), ...readOnly });
      setPassword("");
      setForgetServer(false);
      setRefusals([]);
      setLine(null);
    }
  };

  const remove = async () => {
    if (!savedId) return;
    try {
      const [text, forget] = await Promise.all([intents.connectionDeleteQuestion(savedId), intents.connectionDeleteForget(savedId)]);
      if (text) setDeleting({ id: savedId, text, forget });
    } catch (error: unknown) {
      console.error("connection_delete_question failed", error);
    }
  };

  const duplicate = () => {
    if (!savedId) return;
    leave(() => {
      intents
        .connectionDuplicate(savedId)
        .then((id) => {
          if (!id) return;
          setFresh(id);
          show({ kind: "saved", id });
        })
        .catch((error: unknown) => console.error("connection_duplicate failed", error));
    });
  };

  const onRootKey = (e: KeyboardEvent<HTMLDivElement>) => {
    // (a key a control already took, such as Échap closing « Groupe »'s list, is not the form's: review-qa M4)
    if (ask || deleting || menu || adding || e.defaultPrevented) return;
    if (e.key === "Escape") {
      if (chosen?.kind === "type" || isNew) {
        e.preventDefault();
        cancel();
      } else if (dirty || (bastionId && bastionForm.current?.dirty)) {
        e.preventDefault();
        leave(close);
      }
    } else if (chosen?.kind === "type" && digitOf(e) !== null && !(e.target instanceof HTMLInputElement)) {
      // by the key's place, as the rest of Hold: AZERTY's top row gives & é " ' (review-qa M3)
      const card = cards.find((c) => c.key === String(digitOf(e)));
      if (card) {
        e.preventDefault();
        show({ kind: "new", of: card.kind });
      }
    }
  };

  // the list, filtered: those without a group first, then each group, empty ones included
  const q = fold(filter.trim());
  const shownRows = connections.list.filter((c) => !q || fold(`${c.name} ${c.address} ${KIND_NAMES[c.kind]}`).includes(q)); // name, address, type (spec)
  const ungrouped = shownRows.filter((c) => c.group === null);
  const groups = connections.groups.map((g) => ({ name: g, rows: shownRows.filter((c) => c.group === g) }));

  const onRowKey = (e: KeyboardEvent<HTMLElement>, c: ConnectionView) => {
    if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      e.preventDefault();
      // settings.json unreadable: nothing moves (review-qa m-i)
      if (locked) return;
      send("connection_move", intents.connectionMove(c.id, e.key === "ArrowUp" ? -1 : 1));
      return;
    }
    if (e.key === "Enter") {
      // (a bastion is at right: no connection is chosen, the first has the keyboard)
      e.preventDefault();
      choose(c.id);
    }
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      // the rows on screen, in their order: none of a folded group (review-qa2 m3)
      const onScreen = [...ungrouped, ...groups.flatMap((g) => (folded.has(g.name) ? [] : g.rows))];
      const i = onScreen.findIndex((r) => r.id === c.id);
      const next = onScreen[i + (e.key === "ArrowUp" ? -1 : 1)];
      if (next) {
        // the focus follows once the row is chosen: after the answer to « pas appliqués », not under « Rester » (review-qa m-k)
        focusAfter.current = next.id;
        choose(next.id);
      }
    }
  };

  const drop = (e: DragEvent, group: string | null, index: number) => {
    const id = e.dataTransfer.getData("text/x-hold-connection");
    if (!id || locked) return;
    e.preventDefault();
    // `index` counts the rows on screen; Rust counts all the group's, those a filter hides too (review-qa m-h)
    const all = connections.list.filter((c) => c.group === group);
    const onScreen = shownRows.filter((c) => c.group === group);
    const before = onScreen[index];
    const at = before ? all.findIndex((c) => c.id === before.id) : all.length;
    send("connection_place", intents.connectionPlace(id, group, at));
  };

  const addGroup = () => {
    setMenu(null);
    intents
      .connectionFolderCreate(null)
      .then((path) => setEditingGroup(path))
      .catch((error: unknown) => console.error("connection_folder_create failed", error));
  };

  const row = (c: ConnectionView, index: number) => (
    <div
      key={c.id}
      role="option"
      aria-selected={c.id === savedId}
      data-id={c.id}
      tabIndex={c.id === savedId || (!savedId && index === 0) ? 0 : -1}
      draggable={!locked}
      className="hold-conn-row"
      onClick={() => choose(c.id)}
      onKeyDown={(e) => onRowKey(e, c)}
      onDragStart={(e) => e.dataTransfer.setData("text/x-hold-connection", c.id)}
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.stopPropagation(); // (its group would place it last)
        drop(e, c.group, index);
      }}
      onContextMenu={(e) => {
        if (c.group !== null) return;
        e.preventDefault();
        setMenu({ x: e.clientX, y: e.clientY, group: null, full: false });
      }}
    >
      <span aria-hidden="true" className="hold-conn-grip">
        ⋮⋮
      </span>
      <KindIcon kind={c.kind} />
      <span className="hold-conn-text">
        <span className="hold-conn-line">
          <span className="hold-conn-name">{c.name}</span>
          <span className="hold-conn-kind" title={c.via ?? undefined}>
            {c.via === null ? KIND_NAMES[c.kind] : `${KIND_NAMES[c.kind]} · par ${c.via}`}
          </span>
        </span>
        <span className="hold-conn-addr">{c.address}</span>
      </span>
    </div>
  );

  const newRow = chosen?.kind === "type" || isNew;
  const trial = connections.trial;
  const status = chosen?.kind === "type" ? chooseText(cards.length) : (line?.text ?? (trial?.line ? alertText(trial.line) : NOT_TESTED));
  const statusSpans = chosen?.kind === "type" ? null : line ? line.spans : trial?.line ? (trial.spans ?? null) : null;
  const statusFailed = chosen?.kind !== "type" && !line && Boolean(trial?.failed);
  const refusal = (field: FormField) => refusals.find((r) => r.field === field)?.text;

  return (
    <div className="hold-conn" onKeyDown={onRootKey}>
      <div className="hold-conn-list">
        <div className="hold-conn-tools">
          <button type="button" className="hold-conn-new" disabled={locked} onClick={startNew}>
            Nouvelle connexion
          </button>
          <label className="hold-conn-filter">
            <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24">
              <circle cx="11" cy="11" r="7" />
              <path d="M20 20l-3.5-3.5" />
            </svg>
            <input
              ref={filterRef}
              type="search"
              placeholder="Filtrer"
              aria-label="Filtrer"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
          </label>
        </div>
        <div
          ref={listRef}
          role="listbox"
          aria-label="Connexions"
          className="hold-conn-rows"
          onContextMenu={(e) => {
            if (e.target !== e.currentTarget) return;
            e.preventDefault();
            setMenu({ x: e.clientX, y: e.clientY, group: null, full: false });
          }}
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => e.target === e.currentTarget && drop(e, null, ungrouped.length)}
        >
          {connections.list.length === 0 && !newRow && <span className="hold-conn-none">{NONE_LIST}</span>}
          {ungrouped.map((c, i) => row(c, i))}
          {groups.map((g) => (
            <div key={g.name} className="hold-conn-group" onDragOver={(e) => e.preventDefault()} onDrop={(e) => drop(e, g.name, g.rows.length)}>
              <div
                className="hold-conn-cap"
                role="button"
                tabIndex={-1}
                aria-expanded={!folded.has(g.name)}
                data-folded={folded.has(g.name) || undefined}
                onClick={() => editingGroup !== g.name && toggleGroup(g.name)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setMenu({ x: e.clientX, y: e.clientY, group: g.name, full: true });
                }}
              >
                <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
                  <path d="M2 3.5l3 3 3-3" />
                </svg>
                {editingGroup === g.name ? <GroupField name={g.name} onDone={() => setEditingGroup(null)} /> : g.name}
              </div>
              {!folded.has(g.name) && g.rows.map((c, i) => row(c, i))}
            </div>
          ))}
          {/* (the new row comes last, as in the mockup's ReglagesType) */}
          {newRow && (
            <div role="option" aria-selected="true" className="hold-conn-row" data-new>
              <span aria-hidden="true" className="hold-conn-grip" />
              {isNew && chosen.kind === "new" ? <KindIcon kind={chosen.of} /> : <span className="hold-conn-icon" />}
              <span className="hold-conn-text">
                <span className="hold-conn-line">
                  <span className="hold-conn-name">{NEW_NAME}</span>
                  {chosen.kind === "new" && <span className="hold-conn-kind">{KIND_NAMES[chosen.of]}</span>}
                </span>
                <span className="hold-conn-addr">{chosen.kind === "new" ? String(draft?.share ?? draft?.address ?? "") : "type à choisir"}</span>
              </span>
            </div>
          )}
        </div>
        <div className="hold-conn-foot">Glisser pour ranger, ou Alt ↑ Alt ↓. L’ordre est celui de la fenêtre des lecteurs.</div>
        <BastionsSection
          bastions={connections.bastions}
          folded={connections.bastionsFolded}
          selected={bastionId}
          locked={locked}
          onSelect={openBastion}
          addRef={addBastionRef}
          onAdd={() => {
            if (bastionId) bastionForm.current?.stopTest();
            setAdding("section");
          }}
          onFold={foldBastions}
        />
      </div>

      {bastionId ? (
        <div className="hold-conn-form">
          <BastionPane
            key={bastionId}
            id={bastionId}
            name={bastion?.name ?? ""}
            usedBy={connections.list.filter((c) => bastion?.usedBy.includes(c.id))}
            trial={adding ? null : connections.bastionTrial}
            locked={locked}
            handle={bastionForm}
            onOpen={(id) => {
              const c = connections.list.find((x) => x.id === id);
              if (c) leave(() => showRow(c));
            }}
            onGone={() => (connections.list[0] ? showRow(connections.list[0]) : show(null))}
          />
        </div>
      ) : (
        <div className="hold-conn-form">
          <div className="hold-conn-scroll">
            {chosen?.kind === "type" && (
              <>
                <div className="hold-conn-type-head">
                  <span className="hold-conn-type-title">Nouvelle connexion</span>
                  <span className="hold-conn-type-text">Quel serveur voulez-vous ouvrir ? Les champs suivent le type choisi.</span>
                </div>
                <div ref={cardsRef} role="radiogroup" aria-label="Type de connexion" className="hold-conn-cards">
                  {cards.map((c) => (
                    <button
                      key={c.kind}
                      type="button"
                      role="radio"
                      aria-checked={c.kind === hotCard}
                      tabIndex={c.kind === hotCard ? 0 : -1}
                      className="hold-conn-card"
                      onFocus={() => setHotCard(c.kind)}
                      data-kind={c.kind}
                      onClick={() => show({ kind: "new", of: c.kind })}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          show({ kind: "new", of: c.kind });
                        } else if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) {
                          // ← → move by one card, ↑ ↓ by a row of two (the grid's columns)
                          e.preventDefault();
                          const i = cards.findIndex((k) => k.kind === c.kind);
                          const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -2, ArrowDown: 2 }[e.key] ?? 0;
                          const next = cards[i + by];
                          if (next) cardsRef.current?.querySelector<HTMLElement>(`[data-kind="${next.kind}"]`)?.focus();
                        }
                      }}
                    >
                      <span className="hold-conn-card-key">{c.key}</span>
                      <span className="hold-conn-card-text">
                        <span className="hold-conn-card-name">{c.name}</span>
                        <span className="hold-conn-card-sub">{c.text}</span>
                        <span className="hold-conn-card-ex">{c.ex}</span>
                      </span>
                    </button>
                  ))}
                </div>
                <span className="hold-conn-once">{ONCE}</span>
              </>
            )}
            {none && (
              <div className="hold-conn-nothing">
                <span className="hold-conn-type-title">{NONE_TITLE}</span>
                <span className="hold-conn-type-text">{NONE_TEXT}</span>
                <span>
                  <button ref={noneRef} type="button" className="hold-conn-button" disabled={locked} onClick={startNew}>
                    {NEW_NAME}
                  </button>
                </span>
                <span className="hold-conn-once">{ONCE}</span>
              </div>
            )}
            {draft && (chosen?.kind === "saved" || isNew) && (
              <ConnectionForm
                keeps={keeps}
                sftpSaved={sftpSaved}
                savedAccount={saved0?.kind === "ftp" ? ftpAccountOf(saved0) : null}
                savedS3={saved0?.kind === "s3" ? saved0 : null}
                s3Line={connections.s3 && connections.s3.state !== "present" ? (connections.s3.line ?? connections.s3.short) : null}
                draft={draft}
                via={
                  <ViaField
                    value={via}
                    route={route}
                    bastions={connections.bastions}
                    locked={locked}
                    onPick={(id) => goBy(id ?? undefined)}
                    onAdd={() => setAdding("field")}
                    onManage={manageBastions}
                  />
                }
                isNew={isNew}
                groups={connections.groups}
                password={password}
                kept={kept}
                forgetServer={forgetServer}
                onForgetServer={(on) => {
                  setForgetServer(on);
                  setLine(null);
                }}
                locked={locked}
                refusal={refusal}
                onSet={set}
                onName={(name) => {
                  setNameTouched(true);
                  set({ name });
                }}
                onPassword={(p) => {
                  setPassword(p);
                  send("connection_test_clear", intents.connectionTestClear());
                }}
                onDuplicate={duplicate}
                onRemove={() => void remove()}
              />
            )}
          </div>
          {/* (nothing to test or apply without any connection: no bar, mockup connexions-vide, B) */}
          {!none && (
            <div className="hold-conn-bar">
              {chosen?.kind !== "type" && draft && (
                <button
                  type="button"
                  className="hold-conn-button"
                  disabled={locked || Boolean(trial?.busy)}
                  onClick={() => portRefused(draft) || send("connection_test", intents.connectionTest(sent(draft), passwordSent()))}
                >
                  {trial?.button ?? "Tester"}
                </button>
              )}
              <span className="hold-conn-status" role="status" data-failed={statusFailed || undefined} title={status}>
                {statusSpans ? statusSpans.map((piece, i) => (piece.mono ? <Mono key={i}>{piece.text}</Mono> : piece.text)) : status}
              </span>
              {/* the buttons together: on a line of their own when the place lacks, in their order, on the right (design-ux, 18:40Z) */}
              <span className="hold-conn-actions">
                {chosen?.kind !== "type" && draft && (
                  <button
                    type="button"
                    className="hold-conn-button"
                    disabled={isNew || !openIn}
                    onClick={() => savedId && leave(() => openIn?.(savedId))}
                  >
                    Ouvrir dans le volet
                  </button>
                )}
                {(chosen?.kind === "type" || draft) && (
                  <>
                    <button type="button" className="hold-conn-button" onClick={cancel}>
                      Annuler
                    </button>
                    <button
                      type="button"
                      className="hold-conn-button"
                      data-primary
                      disabled={locked || (chosen?.kind === "saved" && !dirty)}
                      onClick={() => (chosen?.kind === "type" ? show({ kind: "new", of: hotCard }) : submit())}
                    >
                      {chosen?.kind === "type" ? "Continuer" : isNew ? "Créer" : "Appliquer"}
                    </button>
                  </>
                )}
              </span>
            </div>
          )}
        </div>
      )}

      {menu && !locked && (
        <GroupMenu
          at={menu}
          onClose={() => setMenu(null)}
          onNew={addGroup}
          onRename={() => {
            setMenu(null);
            setEditingGroup(menu.group);
          }}
          onRemove={() => {
            setMenu(null);
            if (menu.group) send("connection_folder_remove", intents.connectionFolderRemove(menu.group));
          }}
        />
      )}
      {adding && <AddBastionDialog trial={connections.bastionTrial} onAdded={bastionAdded} onClose={() => setAdding(null)} />}
      {deleting && (
        <ConnectionDeleteDialog
          question={deleting.text}
          forget={deleting.forget}
          onCancel={() => setDeleting(null)}
          onDelete={(forget) => {
            setDeleting(null);
            send("connection_delete", intents.connectionDelete(deleting.id, forget));
            setDraft(null);
            const next = connections.list.find((c) => c.id !== deleting.id);
            show(next ? { kind: "saved", id: next.id } : null);
          }}
        />
      )}
      {/* (last, above « Ajouter un bastion » and its question: the title bar and the drives' window ask over them) */}
      {ask && (
        <Question
          title={ask.title}
          buttons={[
            ...(ask.apply ? [{ text: "Appliquer", act: () => (bastionId ? bastionForm.current?.submit(ask.then) : submit(ask.then)) }] : []),
            { text: "Abandonner", act: () => ask.then() },
          ]}
          onStay={() => setAsk(null)}
          onDone={() => setAsk(null)}
        />
      )}
    </div>
  );
}

/**
 * A form as compared to the one saved: what Rust reads, « Aucun » group or none the same (Rust writes no `group` for
 * none, review-qa m-f).
 * @param d - The form.
 * @returns Its comparable text.
 */
function shape(d: Draft): string {
  const s = { ...sent(d) };
  if (s.group === null) delete s.group;
  return JSON.stringify(s);
}

/**
 * The result line of an answer of « Créer » or « Appliquer »: the pieces Rust gives (the line Windows gives, B), else
 * its plain line; none for neither.
 * @param answer - The answer.
 * @returns The line, or `null`.
 */
function answerLine(answer: FormAnswer): { text: string; spans: Span[] | null } | null {
  if (answer.spans?.length) return { text: answer.spans.map((s) => s.text).join(""), spans: answer.spans };
  return answer.line === null ? null : { text: answer.line, spans: null };
}

/**
 * A group's title as a field (« Nouveau groupe », « Renommer »; design-ux 7 and qitem-20261227020406-cc6dd0e1): its text
 * selected. Entrée keeps what is typed, or shows the refusal in coral under it, the field staying open; Échap, or leaving
 * it with a name refused, gives back the name it had. A group in a folder shows and sends its last name only.
 * @param props - `name`, the group's path; `onDone`.
 * @returns The field.
 */
export function GroupField({ name, onDone }: { name: string; onDone: () => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const last = name.slice(name.lastIndexOf("/") + 1);
  const [refusal, setRefusal] = useState<string | null>(null);
  const done = useRef(false);
  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  const finish = () => {
    done.current = true;
    onDone();
  };
  const keep = (showRefusal: boolean) => {
    const typed = ref.current?.value ?? "";
    if (typed.trim() === last) return finish();
    intents
      .connectionFolderRename(name, typed)
      .then(finish)
      .catch((error: unknown) => {
        if (showRefusal) setRefusal(String(error));
        else finish();
      });
  };
  return (
    <span className="hold-conn-group-field">
      <input
        ref={ref}
        className="hold-rename hold-set-rename"
        aria-label="Nom du groupe"
        defaultValue={last}
        onClick={(e) => e.stopPropagation()}
        onBlur={() => !done.current && keep(false)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") {
            e.preventDefault();
            keep(true);
          } else if (e.key === "Escape") {
            e.preventDefault();
            finish();
          }
        }}
        onChange={() => setRefusal(null)}
      />
      {refusal && <span className="hold-conn-refusal">{refusal}</span>}
    </span>
  );
}

/**
 * The group's menu (design-ux 7): « Nouveau groupe », « Renommer », « Supprimer le groupe »; only « Nouveau groupe » on a
 * row without a group or the list's empty part.
 * @param props - `at`; what each entry does; `onClose`.
 * @returns The menu.
 */
function GroupMenu({
  at,
  onNew,
  onRename,
  onRemove,
  onClose,
}: {
  at: { x: number; y: number; full: boolean };
  onNew: () => void;
  onRename: () => void;
  onRemove: () => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>("button")?.focus();
    const away = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && onClose();
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [onClose]);
  const onKey = (e: KeyboardEvent) => {
    const items = [...(ref.current?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      items[(i + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
    }
  };
  return (
    <div ref={ref} role="menu" className="hold-menu hold-conn-menu" style={{ left: at.x, top: at.y }} onKeyDown={onKey}>
      <button type="button" role="menuitem" className="hold-menu-item" onClick={onNew}>
        Nouveau groupe
      </button>
      {at.full && (
        <>
          <button type="button" role="menuitem" className="hold-menu-item" onClick={onRename}>
            Renommer
          </button>
          <button type="button" role="menuitem" className="hold-menu-item" onClick={onRemove}>
            Supprimer le groupe
          </button>
        </>
      )}
    </div>
  );
}

/**
 * A question before leaving a form (spec « Formulaire modifié et non appliqué »): its title, then « Appliquer » when
 * offered, « Abandonner », and « Rester », the default (Échap). Above every window of the section; it alone has the keyboard.
 * @param props - `title`; `buttons`, before « Rester »; `onStay`; `onDone`, once a button other than « Rester » acted.
 * @returns The dialog.
 */
function Question({
  title,
  buttons,
  onStay,
  onDone,
}: {
  title: string;
  buttons: { text: string; act: () => void }[];
  onStay: () => void;
  onDone: () => void;
}) {
  const stayRef = useRef<HTMLButtonElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  /** Gives the keyboard back: where it was, else in the window that is now the topmost under this one. */
  const giveBack = useRef(() => {});
  useLayoutEffect(() => {
    const box = boxRef.current;
    const before = document.activeElement;
    stayRef.current?.focus();
    // (a window under this one that opens or closes meanwhile takes no keyboard)
    const keep = (e: FocusEvent) => {
      if (!box?.contains(e.target as Node)) stayRef.current?.focus();
    };
    document.addEventListener("focusin", keep);
    const release = () => document.removeEventListener("focusin", keep);
    giveBack.current = () => {
      release();
      const under = [...document.querySelectorAll('[aria-modal="true"]')].filter((d) => d !== box).at(-1);
      const first = under && (under.querySelector("input") ?? under.querySelector(".is-primary") ?? under.querySelector("button"));
      const back = under?.contains(before) === false ? first : before;
      if (back instanceof HTMLElement) back.focus();
    };
    return release;
  }, []);
  const stay = () => {
    giveBack.current();
    onStay();
  };
  return (
    <div className="hold-set-veil hold-conn-ask" onMouseDown={keepFocus}>
      <div
        ref={boxRef}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="hold-set-dialog"
        style={{ width: 480 }}
        onKeyDown={(e) => {
          if (tabWithin(e.currentTarget, e)) return;
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            stay();
          }
        }}
      >
        <div className="hold-set-dialog-head">
          <span className="hold-set-dialog-title">{title}</span>
        </div>
        <div className="hold-set-dialog-foot">
          <span className="hold-set-dialog-note" />
          {buttons.map((b) => (
            <button
              key={b.text}
              type="button"
              className="hold-set-dialog-button"
              onClick={() => {
                giveBack.current(); // (before what it does, which may move the keyboard on)
                onDone();
                b.act();
              }}
            >
              {b.text}
            </button>
          ))}
          <button ref={stayRef} type="button" className="hold-set-dialog-button" data-primary onClick={stay}>
            Rester
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * A kind's icon (mockup's list).
 * @param props - `kind`.
 * @returns The icon.
 */
function KindIcon({ kind }: { kind: RemoteKind }) {
  const paths: Record<RemoteKind, ReactNode> = {
    smb: (
      <>
        <rect x="3" y="4" width="18" height="9" rx="2" />
        <path d="M7 8.5h.01M12 13v4M4 20h16M12 17v3" />
      </>
    ),
    sftp: (
      <>
        <rect x="3" y="4" width="18" height="16" rx="2" />
        <path d="M7 9l3 3-3 3M13 15h4" />
      </>
    ),
    ftp: (
      <>
        <circle cx="12" cy="12" r="9" />
        <path d="M3 12h18M12 3c2.5 2.6 3.7 5.6 3.7 9s-1.2 6.4-3.7 9c-2.5-2.6-3.7-5.6-3.7-9S9.5 5.6 12 3z" />
      </>
    ),
    s3: (
      <>
        <ellipse cx="12" cy="6" rx="8" ry="3" />
        <path d="M4 6l2 12.5c.2 1.4 2.8 2.5 6 2.5s5.8-1.1 6-2.5L20 6" />
      </>
    ),
  };
  return (
    <span className="hold-conn-icon">
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        {paths[kind]}
      </svg>
    </span>
  );
}

/**
 * Runs a call without waiting; a failure is logged.
 * @param name - The call, for the log.
 * @param call - Its pending result.
 */
function send(name: string, call: Promise<unknown>): void {
  call.catch((error: unknown) => console.error(`${name} failed`, error));
}

/**
 * Lower case without accents, for « Filtrer ».
 * @param text - The text.
 * @returns It folded.
 */
function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();
}
