import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type MutableRefObject } from "react";
import { intents } from "../lib/ipc";
import { digitOf } from "../lib/keyboard";
import { send } from "../lib/send";
import { ConnectionDeleteDialog } from "../views/ConnectionDeleteDialog";
import { keepFocus, tabWithin } from "../views/modalKeys";
import type { ConnectionsView, FieldError, FormAnswer, FormField, RemoteKind, SettingsGo, Span } from "../lib/snapshot";
import { AddBastionDialog, BastionList, BastionPane, type BastionHandle } from "./bastions";
import { alertText, Mono } from "./formParts";
import { BastionField, useRoute } from "./via";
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
  ftpMoved,
} from "./connectionDraft";
import { NEW_NAME, ConnectionForm } from "./connectionForm";
import { ConnectionList, ConnectionTabs, ONCE, type ConnectionsTab } from "./connectionList";
import { useFolds } from "./folderActions";

/** Section Connexions' lead, no longer drawn (mockup `Reglages.dc.html`, without « Importer depuis Total Commander », abandoned on 2026-12-25). */
export const CONNECTIONS_LEAD =
  "Les serveurs que Hold ouvre comme des dossiers. Ils s’ouvrent sous la puce du lecteur (Alt F1, Alt F2) ; un partage \\\\serveur s’ouvre aussi sans connexion, en tapant son adresse.";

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

/** The status before « Tester ». */
const NOT_TESTED = "Pas encore testée.";

/** What the section shows: one of its two lists, the kind's choice of a new connection, or a page. */
export type Page =
  | { at: "list"; tab: ConnectionsTab }
  /** `folder`: the one the new connection goes in. */
  | { at: "type"; folder: string | null }
  /** `id`: `null` for a new one, started in `folder`. `from`: the bastion it was opened from, to go back to. */
  | { at: "connection"; id: string | null; folder?: string | null; from?: string }
  | { at: "bastion"; id: string };

/** What has the keyboard in a list: the row of `what`, the button that adds (`add`) or the tab; `on`, once it has it. */
interface Landing {
  what: string;
  on: HTMLElement | null;
}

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
 * Paramètres › Connexions (spec `2026-12-29-hold-reglages-connexions-design`; mockup `reglages-connexions`): the list,
 * full width, and a page for each connection; its bastions in a second tab, each with its page. A new connection starts by
 * the choice of its kind. Under a page, « Tester » and its line, « Ouvrir dans le volet », « Annuler », « Appliquer » or
 * « Créer ». Leaving a page changed asks first, but by « Annuler »; `guard` lets the window ask too (another section, the
 * cross).
 * @param props - `connections` and `offered`, from the snapshot; `go`, where the drives' window asks to go; `locked`,
 * settings.json does not read; `openIn`, opens a connection in the files window's active tab (`null` when there is none);
 * `guard`, set to what the window asks before leaving; `back`, set to what the window's Échap does first: from a page, the
 * way back to its list (`true`: nothing else to do).
 * @returns The section.
 */
export function ConnectionsSection({
  connections,
  offered,
  go,
  locked,
  openIn,
  guard,
  back,
}: {
  connections: ConnectionsView;
  offered: readonly RemoteKind[];
  go: SettingsGo | null;
  locked: boolean;
  openIn: ((id: string) => void) | null;
  guard: MutableRefObject<LeaveGuard | null>;
  back: MutableRefObject<(() => boolean) | null>;
}) {
  // without any connection, the type's step opens by itself (owner, mockup connexions-vide, A)
  const [page, setPage] = useState<Page>(() =>
    connections.list.length > 0 || locked ? { at: "list", tab: "connections" } : { at: "type", folder: null },
  );
  // which page this is: an answer asked for on another one comes too late
  const visit = useRef(0);
  const [draft, setDraft] = useState<Draft | null>(null);
  // the draft « Créer » sent, when it changed before the answer: what was typed since goes over the saved form
  const carried = useRef<Draft | null>(null);
  const [base, setBase] = useState<string>("");
  const [password, setPassword] = useState("");
  // each « show » is a new page: a saved connection's form is read again, even the one already open (F4 on it, review-qa2 M1)
  const [formSeq, setFormSeq] = useState(0);
  // the connection Rust has just created or duplicated, maybe not yet in the snapshot: not a removed one (review-qa2 M2)
  const [fresh, setFresh] = useState<string | null>(null);
  // the page whose « Créer » or « Appliquer » is not answered yet: a second click sends nothing (review-qa2 d2)
  const busy = useRef<number | null>(null);
  // « Mon compte Windows » while Windows keeps another account's password for the server (owner, e91df7b6, A): that
  // account, and the box that forgets it at « Créer » or « Appliquer », unticked
  const [kept, setKept] = useState<string | null>(null);
  const [forgetServer, setForgetServer] = useState(false);
  const [refusals, setRefusals] = useState<FieldError[]>([]);
  // the result line of « Créer » / « Appliquer »: its text, and its pieces when Rust gives them (owner, e91df7b6, B)
  const [line, setLine] = useState<{ text: string; spans: Span[] | null } | null>(null);
  const [nameTouched, setNameTouched] = useState(false);
  // the text typed in « Bastion » that is no bastion chosen: nothing is sent while there is one, the connection would go
  // another way than the one shown
  const [waiting, setWaiting] = useState<string | null>(null);
  const bastionField = useRef<(() => void) | null>(null);
  const [filter, setFilter] = useState("");
  const [ask, setAsk] = useState<Ask | null>(null);
  const [deleting, setDeleting] = useState<{ id: string; text: string; forget: string | null } | null>(null);
  // the folders folded by a click on their title (the view's own: nothing is saved); kept, as the filter, under a page
  const folds = useFolds(connections.groups);
  const { folded, toggle: toggleFolder } = folds;
  const [hotCard, setHotCard] = useState<RemoteKind>(offered[0] ?? "smb");
  const cards = cardsOf(offered);
  const cardsRef = useRef<HTMLDivElement>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const pageRef = useRef<HTMLDivElement>(null);
  const addBastionRef = useRef<HTMLButtonElement>(null);
  const panel = useId();

  const savedId = page.at === "connection" ? page.id : null;
  // the bastion shown, and what its page holds when it is left; « Ajouter un bastion »
  const bastionId = page.at === "bastion" ? page.id : null;
  const bastion = connections.bastions.find((b) => b.id === bastionId) ?? null;
  const bastionForm = useRef<BastionHandle | null>(null);
  const [adding, setAdding] = useState(false);
  const saved = savedId ? (connections.list.find((c) => c.id === savedId) ?? null) : null;
  const isNew = page.at === "connection" && page.id === null;
  const started = page.at === "connection" && isNew && draft !== null && (waiting !== null || filled(draft, password, page.folder ?? null));
  const dirty = draft !== null && (isNew ? started : shape(draft) !== base || password !== "" || forgetServer || waiting !== null);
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
  }, [keptFor, page]);

  // a saved connection's form, read from Rust each time it is chosen (never a secret)
  useEffect(() => {
    if (!savedId) return;
    let live = true;
    intents
      .connectionForm(savedId)
      .then((form) => {
        if (!live) return;
        const shown = form ? fromRust(form) : null;
        const was = carried.current;
        carried.current = null;
        setDraft((now) => (shown && now && was ? { ...shown, ...changedSince(was, now) } : shown));
        setBase(shown ? shape(shown) : "null");
      })
      .catch((error: unknown) => console.error("connection_form failed", error));
    return () => {
      live = false;
    };
  }, [savedId, formSeq]);
  if ((saved ?? bastion)?.id === fresh) setFresh(null);
  // (no field « Bastion » any more: its text holds nothing back)
  if (waiting !== null && draft && draft.kind !== "sftp") setWaiting(null);
  // a connection or a bastion removed meanwhile (here, in the drives' window or in settings.json): its page goes, its list
  // is back (review-qa m-e; what was typed in it could not be applied: Rust answers `gone`)
  const openId = savedId ?? bastionId;
  const removed = openId !== null && !saved && !bastion && fresh !== openId;
  useEffect(() => {
    if (removed) toGone();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once it is gone only
  }, [removed]);

  // what has the keyboard in the list shown; where each list was scrolled
  const land = useRef<Landing | null>(null);
  const tops = useRef<Record<ConnectionsTab, number>>({ connections: 0, bastions: 0 });

  /** Clears the page's state, then shows `next`; `what` has the keyboard in a list: a row's id, `add` or `tab`. */
  const show = (next: Page, what = "add") => {
    if (page.at === "list" && listRef.current) tops.current[page.tab] = listRef.current.scrollTop;
    visit.current += 1;
    land.current = { what, on: null };
    carried.current = null;
    setPage(next);
    setAdding(false);
    setAsk(null);
    setDeleting(null);
    setFormSeq((n) => n + 1);
    setDraft(null);
    setBase("");
    setPassword("");
    setRefusals([]);
    setLine(null);
    setNameTouched(false);
    setWaiting(null);
    send("connection_test_clear", intents.connectionTestClear());
  };

  // the bastion a connection's page was opened from
  const from = page.at === "connection" ? page.from : undefined;
  const cameFrom: ConnectionsTab = page.at === "bastion" || from !== undefined ? "bastions" : "connections";

  /** The list a page came from, the keyboard on its row, or on the bastion it came from; `tab` for another list. */
  const toList = (tab?: ConnectionsTab) => show({ at: "list", tab: tab ?? cameFrom }, (tab ? undefined : from) ?? openId ?? "add");

  /** The list of a connection or a bastion that is gone: its row, if it is still drawn, goes too. */
  const toGone = () => show({ at: "list", tab: cameFrom }, from);

  // the page just shown takes the keyboard (at the type's step from the start: 1 to 4 choose a card)
  useLayoutEffect(() => {
    if (page.at === "type") cardsRef.current?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
    else if (page.at !== "list" && !pageRef.current?.contains(document.activeElement)) pageRef.current?.focus();
  }, [page]);

  // so does the list, on the row left: read from the snapshot as it is now, the connection may have changed folder or name.
  // Not the list the section opens on: the keyboard is on the section's name
  useLayoutEffect(() => {
    const to = land.current;
    if (page.at !== "list" || !to) return;
    // (once there, only a row that a later snapshot took away is looked for again: it may come after Rust's answer)
    if (to.on && (to.on.isConnected || document.activeElement !== document.body)) return;
    if (!to.on && listRef.current) listRef.current.scrollTop = tops.current[page.tab];
    const find = (selector: string) => rootRef.current?.querySelector<HTMLElement>(selector) ?? null;
    const left = page.tab === "connections" ? connections.list.find((c) => c.id === to.what) : undefined;
    const typed = filter.trim() !== "";
    // (a folder's fold hides its own block only; under the filter nothing is folded)
    if (left?.group && !typed && folded.has(left.group)) {
      toggleFolder(left.group);
      return;
    }
    const tab = find('[role="tab"][aria-selected="true"]');
    // (the list shown has one of the two buttons that add; a disabled one takes no keyboard)
    const add = addBastionRef.current?.disabled === false ? addBastionRef.current : find(".hold-conn-new:not(:disabled)");
    to.on = to.what === "tab" ? tab : (find(`[data-id="${to.what}"]`) ?? (left && typed ? find(".hold-conn-filter input") : null) ?? add ?? tab);
    to.on?.focus();
  }, [page, connections, folded, toggleFolder, filter]);

  /** Runs `then` once the form is left: asks first when it holds changes (spec, « Formulaire modifié et non appliqué »). */
  const leave = (then: () => void): boolean => {
    if (started) {
      setAsk({ title: "Abandonner la nouvelle connexion ?", apply: false, then });
      return true;
    }
    // (one just created may not be in the snapshot yet: its name is the form's)
    if (savedId && dirty) {
      setAsk({ title: `Les changements de ${saved?.name ?? saved0?.name} ne sont pas appliqués.`, apply: true, then });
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

  back.current = () => {
    if (page.at === "list") return false;
    // (a question or a window over the page has its own Échap)
    if (!ask && !deleting && !adding) leave(() => toList());
    return true;
  };

  const startNew = (folder: string | null) => leave(() => show({ at: "type", folder }));
  const startOf = (kind: RemoteKind) => {
    const folder = page.at === "type" ? page.folder : null;
    show({ at: "connection", id: null, folder });
    setDraft(folder === null ? blank(kind) : { ...blank(kind), group: folder });
  };
  const openConnection = (id: string) => leave(() => show({ at: "connection", id }));
  /** Shows a connection asked for from elsewhere than its row: a filter that hides it goes, for the way back. */
  const reach = (id: string) => {
    setFilter("");
    show({ at: "connection", id });
  };
  const openBastion = (id: string) => leave(() => show({ at: "bastion", id }));
  /** A connection that goes through `bastion`, opened from there: the way back is the bastions' tab. */
  const openThrough = (id: string, bastion: string) => show({ at: "connection", id, from: bastion });
  // « Bastion »: the one a connection's form goes through, SMB's apart, and the way it goes
  const via = typeof draft?.bastion === "string" ? draft.bastion : null;
  const route = useRoute(
    draft && draft.kind !== "smb" ? sent(draft) : null,
    connections.bastions.some((b) => b.id === via),
  );
  // another way than the one saved: the password kept is not for it (Rust forgets it at « Appliquer »)
  const sftpSaved = saved0?.kind === "sftp" ? sftpKeptFor({ ...saved0, address: sftpCompose(saved0) }) : null;
  // (S3: its key signs and is never sent, so it is kept whatever the way)
  const goBy = (id: string | undefined) => {
    if (!draft) return;
    if (draft.kind === "sftp") set(sftpMoved(draft, sftpSaved, { bastion: id }));
    else if (draft.kind === "ftp") set(ftpMoved(draft, saved0?.kind === "ftp" ? ftpAccountOf(saved0) : null, id));
    else set({ bastion: id });
  };
  const bastionAdded = (id: string) => {
    setAdding(false);
    setFresh(id);
    openBastion(id);
  };

  // the drives' window: « Nouvelle connexion… » (N), « Gérer les connexions… » (G), F4 on a connection
  const goSeq = go?.seq ?? 0;
  useEffect(() => {
    if (!go) return;
    const to = go.to;
    const done = () => send("settings_went", intents.settingsWent(go.seq));
    if (to.kind === "new") startNew(null);
    else if (to.kind === "connection") leave(() => reach(to.id));
    // (without any connection, the type's step stays open)
    else if (page.at === "list" ? page.tab === "bastions" : page.at !== "type" || connections.list.length > 0) leave(() => toList("connections"));
    done();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [goSeq]);

  // leaving the section (another section, Paramètres closed) closes the form, so its « Tester » line goes (decision 167,
  // review-qa M5): Rust keeps it until told
  useEffect(() => () => send("connection_test_clear", intents.connectionTestClear()), []);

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

  // the form as it is when an answer comes, not as it was sent
  const typed = useRef({ draft, password, waiting, forgetServer });
  typed.current = { draft, password, waiting, forgetServer };

  /** The form is still the one of `was`; a password or a tick gone since (applied, or undone) is no loss. */
  const unchanged = (was: typeof typed.current) => {
    const now = typed.current;
    return (
      now.draft !== null &&
      was.draft !== null &&
      shape(now.draft) === shape(was.draft) &&
      (now.password === was.password || now.password === "") &&
      (now.forgetServer === was.forgetServer || !now.forgetServer) &&
      now.waiting === was.waiting
    );
  };

  /** Reads again whether Windows still keeps a password for what was just applied; the fields stay as they are. */
  const readKept = (id: string) => {
    const at = visit.current;
    intents
      .connectionForm(id)
      .then((form) => {
        if (visit.current === at && form) setDraft((d) => d && { ...d, keeps: form.keeps, windowsKeeps: form.windowsKeeps });
      })
      .catch((error: unknown) => console.error("connection_form failed", error));
  };

  const answered = (answer: FormAnswer | null, then?: () => void) => {
    if (!answer) return;
    if (answer.gone) {
      toGone();
      return;
    }
    if (answer.refusals.length > 0) {
      setRefusals(answer.refusals);
      return;
    }
    setRefusals([]); // (those of an earlier try)
    if (answer.id) {
      // created: its form, « Ouvrir dans le volet » active again (design-ux, 6)
      setFresh(answer.id);
      const now = typed.current;
      if (draft && (now.draft !== draft || now.password !== password || now.waiting !== null)) {
        // (typed meanwhile: the same page goes on, now the new connection's, with the keyboard)
        visit.current += 1;
        carried.current = draft;
        setFilter("");
        setAsk(null);
        setBase(shape(draft));
        setPassword((p) => (p === password ? "" : p));
        setPage({ at: "connection", id: answer.id });
      } else reach(answer.id);
      // « Créé. », and what Windows keeps (decision of the owner, e91df7b6, B), when Rust says it
      setLine(answerLine(answer));
    } else if (draft) {
      setBase(shape(draft));
      setPassword((now) => (now === password ? "" : now)); // (the one sent, not one typed since)
      if (forgetServer) {
        setForgetServer(false);
        setKept(null);
      }
      setLine(answerLine(answer));
      if (savedId) readKept(savedId);
    }
    // (changed since it was sent: neither the way out nor the connection it opens is for what is shown; the page stays)
    const now = typed.current;
    const same = draft && now.draft && shape(now.draft) === shape(draft) && now.password === password && now.forgetServer === forgetServer;
    if (same && now.waiting === null) then?.();
  };

  // a port out of range is refused here, nothing sent: Rust would keep its default in silence (recette 1.6)
  const portRefused = (d: Draft) => {
    const refused = portRefusal(d);
    if (refused) setRefusals([refused]);
    return refused !== null;
  };

  // a text in « Bastion » that is no choice, or a bastion being made: nothing goes, the keyboard is back in the field
  const bastionWaits = () => {
    if (waiting === null || draft?.kind !== "sftp") return false;
    bastionField.current?.();
    return true;
  };

  const submit = (then?: () => void) => {
    const at = visit.current;
    if (!draft || locked || busy.current === at || bastionWaits()) return;
    if (portRefused(draft)) return;
    const forget = forgetServer && kept !== null;
    const asked = isNew
      ? intents.connectionCreate(sent(draft), passwordSent(), forget)
      : savedId
        ? intents.connectionApply(savedId, sent(draft), passwordSent(), forget)
        : null;
    if (!asked) return;
    busy.current = at;
    asked
      // (the page left meanwhile, by « Annuler » or « Abandonner »: nothing here is its any more)
      .then((a) => visit.current === at && answered(a, then))
      .catch((error: unknown) => console.error(isNew ? "connection_create failed" : "connection_apply failed", error))
      .finally(() => {
        if (busy.current === at) busy.current = null;
      });
  };

  const remove = async () => {
    if (!savedId) return;
    const at = visit.current;
    try {
      const [text, forget] = await Promise.all([intents.connectionDeleteQuestion(savedId), intents.connectionDeleteForget(savedId)]);
      if (text && visit.current === at) setDeleting({ id: savedId, text, forget });
    } catch (error: unknown) {
      console.error("connection_delete_question failed", error);
    }
  };

  const duplicate = () => {
    if (!savedId) return;
    leave(() => {
      const at = visit.current;
      const was = typed.current;
      intents
        .connectionDuplicate(savedId)
        .then((id) => {
          // (typed since: the page stays, the copy is in the list)
          if (!id || visit.current !== at || !unchanged(was)) return;
          setFresh(id);
          if (from === undefined) reach(id);
          else openThrough(id, from);
        })
        .catch((error: unknown) => console.error("connection_duplicate failed", error));
    });
  };

  const onRootKey = (e: KeyboardEvent<HTMLDivElement>) => {
    // (a key a control already took, such as Échap closing « Dossier »'s list, is not the page's: review-qa M4)
    if (ask || deleting || adding || e.defaultPrevented) return;
    if (e.key === "Escape") {
      // (on a list, it is the window's)
      if (back.current?.()) e.preventDefault();
    } else if (page.at === "type" && digitOf(e) !== null) {
      // by the key's place, as the rest of Hold: AZERTY's top row gives & é " ' (review-qa M3)
      const card = cards.find((c) => c.key === String(digitOf(e)));
      if (card) {
        e.preventDefault();
        startOf(card.kind);
      }
    }
  };

  const choosing = page.at === "type";
  const trial = connections.trial;
  const status = choosing ? chooseText(cards.length) : (line?.text ?? (trial?.line ? alertText(trial.line) : NOT_TESTED));
  const statusSpans = choosing ? null : line ? line.spans : trial?.line ? (trial.spans ?? null) : null;
  const statusFailed = !choosing && !line && Boolean(trial?.failed);
  const refusal = (field: FormField) => refusals.find((r) => r.field === field)?.text;

  const tabs = (tab: ConnectionsTab) => (
    <ConnectionTabs
      tab={tab}
      counts={{ connections: connections.list.length, bastions: connections.bastions.length }}
      panel={panel}
      onTab={(next) => show({ at: "list", tab: next }, "tab")}
    />
  );
  const backTo = (text: string) => (
    <button type="button" className="hold-conn-button hold-conn-back" onClick={() => leave(() => toList())}>
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
        <path d="M15 6l-6 6 6 6" />
      </svg>
      {text}
    </button>
  );
  const pageName = bastionId ? (bastion?.name ?? "Bastion") : (saved?.name ?? NEW_NAME);

  return (
    <div ref={rootRef} className="hold-conn" onKeyDown={onRootKey}>
      {page.at === "list" && page.tab === "connections" ? (
        <ConnectionList
          key="connections"
          connections={connections}
          filter={filter}
          folds={folds}
          locked={locked}
          scroller={listRef}
          tabs={tabs("connections")}
          panel={panel}
          onFilter={(text) => {
            land.current = null;
            setFilter(text);
          }}
          onOpen={openConnection}
          onNew={startNew}
          onLand={(row) => {
            land.current = row && { what: row.id, on: row.on };
          }}
        />
      ) : page.at === "list" ? (
        <div key="bastions" ref={listRef} className="hold-conn-scroll" data-list>
          <BastionList
            tabs={tabs("bastions")}
            panel={panel}
            bastions={connections.bastions}
            connections={connections.list}
            locked={locked}
            addRef={addBastionRef}
            onOpen={openBastion}
            onAdd={() => setAdding(true)}
            onConnection={openThrough}
          />
        </div>
      ) : (
        <div key={formSeq} ref={pageRef} role="group" aria-label={pageName} tabIndex={-1} className="hold-conn-page">
          {bastionId ? (
            <BastionPane
              id={bastionId}
              name={bastion?.name ?? ""}
              top={backTo("Bastions")}
              usedBy={connections.list.filter((c) => bastion?.usedBy.includes(c.id))}
              trial={connections.bastionTrial}
              locked={locked}
              handle={bastionForm}
              onOpen={(id) => leave(() => openThrough(id, bastionId))}
              onCancel={() => toList()}
              onGone={toGone}
            />
          ) : (
            <>
              <div className="hold-conn-scroll">
                {backTo(from === undefined ? "Connexions" : "Bastions")}
                {choosing && (
                  <>
                    <div className="hold-conn-type-head">
                      <h1>{NEW_NAME}</h1>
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
                          onClick={() => startOf(c.kind)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              startOf(c.kind);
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
                {draft && (
                  <ConnectionForm
                    keeps={keeps}
                    sftpSaved={sftpSaved}
                    savedAccount={saved0?.kind === "ftp" ? ftpAccountOf(saved0) : null}
                    savedS3={saved0?.kind === "s3" ? saved0 : null}
                    s3Line={connections.s3 && connections.s3.state !== "present" ? (connections.s3.line ?? connections.s3.short) : null}
                    draft={draft}
                    via={
                      <BastionField
                        value={via}
                        proxied={draft.kind === "ftp" && draft.proxy === true}
                        route={route}
                        bastions={connections.bastions}
                        locked={locked}
                        waiting={waiting}
                        onWaiting={(text) => {
                          setWaiting(text);
                          // (what was said is not of the way being typed)
                          setLine(null);
                          send("connection_test_clear", intents.connectionTestClear());
                        }}
                        focusRef={bastionField}
                        onPick={(id) => goBy(id ?? undefined)}
                      />
                    }
                    isNew={isNew}
                    groups={connections.groups}
                    savedGroup={typeof saved0?.group === "string" ? saved0.group : null}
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
              <div className="hold-conn-bar">
                {!choosing && draft && (
                  <button
                    type="button"
                    className="hold-conn-button"
                    disabled={locked || Boolean(trial?.busy)}
                    onClick={() =>
                      bastionWaits() || portRefused(draft) || send("connection_test", intents.connectionTest(sent(draft), passwordSent()))
                    }
                  >
                    {trial?.button ?? "Tester"}
                  </button>
                )}
                <span className="hold-conn-status" role="status" data-failed={statusFailed || undefined} title={status}>
                  {statusSpans ? statusSpans.map((piece, i) => (piece.mono ? <Mono key={i}>{piece.text}</Mono> : piece.text)) : status}
                </span>
                {/* the buttons together: on a line of their own when the place lacks, in their order, on the right (design-ux, 18:40Z) */}
                <span className="hold-conn-actions">
                  {!choosing && draft && (
                    <button
                      type="button"
                      className="hold-conn-button"
                      disabled={isNew || !openIn}
                      onClick={() => savedId && !bastionWaits() && leave(() => openIn?.(savedId))}
                    >
                      Ouvrir dans le volet
                    </button>
                  )}
                  {(choosing || draft) && (
                    <>
                      <button type="button" className="hold-conn-button" onClick={() => toList()}>
                        Annuler
                      </button>
                      <button
                        type="button"
                        className="hold-conn-button"
                        data-primary
                        disabled={locked || (savedId !== null && !dirty)}
                        onClick={() => (choosing ? startOf(hotCard) : submit())}
                      >
                        {choosing ? "Continuer" : isNew ? "Créer" : "Appliquer"}
                      </button>
                    </>
                  )}
                </span>
              </div>
            </>
          )}
        </div>
      )}

      {adding && <AddBastionDialog trial={connections.bastionTrial} onAdded={bastionAdded} onClose={() => setAdding(false)} />}
      {deleting && (
        <ConnectionDeleteDialog
          question={deleting.text}
          forget={deleting.forget}
          onCancel={() => setDeleting(null)}
          onDelete={(forget) => {
            setDeleting(null);
            send("connection_delete", intents.connectionDelete(deleting.id, forget));
            toGone();
          }}
        />
      )}
      {/* (last, above the question of a bastion's test: the title bar and the drives' window ask over it) */}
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
 * What was typed in a form since a draft of it.
 * @param was - The draft.
 * @param now - The form now.
 * @returns The fields that changed.
 */
function changedSince(was: Draft, now: Draft): Draft {
  return Object.fromEntries([...new Set([...Object.keys(was), ...Object.keys(now)])].filter((k) => was[k] !== now[k]).map((k) => [k, now[k]]));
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
