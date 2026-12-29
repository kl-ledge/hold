import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MutableRefObject,
  type ReactNode,
  type RefObject,
} from "react";
import { intents } from "../lib/ipc";
import { send } from "../lib/send";
import type {
  BastionAnswer,
  BastionDelete,
  BastionTrialView,
  BastionView,
  ConnectionView,
  FieldError,
  FormField,
  RemoteQuestion,
  RouteView,
} from "../lib/snapshot";
import { RemoteQuestionDialog } from "../views/RemoteQuestionDialog";
import { keepFocus, keepRun, modalKey, tabWithin } from "../views/modalKeys";
import { GoIcon, KindIcon, ListHead } from "./connectionList";
import { alertText, BastionIcon, FormCard, FormRow, HostKeyRow, isHostKey, SignInRows, type HostKey, type SshAuth } from "./formParts";
import { ByProgram, ROUTE_WAIT } from "./via";

/** Under a bastion's address (mockup `bastions`). */
const ADDRESS_HINT = "Utilisateur, hôte et port (22 par défaut). Un nom de ~/.ssh/config marche aussi.";
/** The example in a new bastion's empty address. */
const ADDRESS_EXAMPLE = "utilisateur@bastion";
/** The status of a saved bastion before « Tester ». */
const NOT_TESTED = "Pas encore testé.";
/** The question of the test given up. */
const TEST_CANCELLED = "Test annulé.";
/** A bastion's fields, as `bastion_create` and `bastion_apply` take them. */
export interface BastionDraft {
  name: string;
  /** `alice@bastion.exemple.fr:2222`, or a name of `~/.ssh/config`. */
  address: string;
  auth: SshAuth;
  key: string;
  remember: boolean;
}

/** A new bastion's fields. */
const BLANK: BastionDraft = { name: "", address: "", auth: "agent", key: "", remember: true };

/** What Connexions asks of the bastion open at right before leaving it. */
export interface BastionHandle {
  /** Something typed is not applied. */
  dirty: boolean;
  /** « Appliquer », then `then` once Rust took it. */
  submit: (then?: () => void) => void;
}

/** A bastion's sign-in, as its block says it. */
const AUTH_NAMES: Record<SshAuth, string> = { agent: "Agent SSH", key: "Clé", password: "Mot de passe" };
/** Over the bastions (spec « Les bastions »). */
const WHAT_IS = "Un bastion est un serveur SSH par lequel Hold passe pour en atteindre d’autres.";

/**
 * The tab « Bastions »: « Ajouter un bastion » beside the section's title, then a block for each bastion, in their order:
 * its name, address and sign-in, and a button for each connection that goes through it. ↑ ↓ go from a bastion to the next;
 * a click or Entrée opens its page.
 * @param props - `tabs` and `panel`, the section's tabs and the id of what they show; `bastions`; `connections`, all of
 * them; `locked`; `addRef`, set to « Ajouter un bastion »; `onOpen`, a bastion's page; `onAdd`; `onConnection`, a
 * connection's page, from the block of `bastion`.
 * @returns The list, with the section's head.
 */
export function BastionList({
  tabs,
  panel,
  bastions,
  connections,
  locked,
  addRef,
  onOpen,
  onAdd,
  onConnection,
}: {
  tabs: ReactNode;
  panel: string;
  bastions: readonly BastionView[];
  connections: readonly ConnectionView[];
  locked: boolean;
  addRef: RefObject<HTMLButtonElement | null>;
  onOpen: (id: string) => void;
  onAdd: () => void;
  onConnection: (id: string, bastion: string) => void;
}) {
  const listRef = useRef<HTMLDivElement>(null);
  // the bastion Tab goes to: the last one that had the keyboard
  const [stop, setStop] = useState<string | null>(null);
  const tabStop = (bastions.find((b) => b.id === stop) ?? bastions[0])?.id;
  const onRowKey = (e: KeyboardEvent, i: number) => {
    if (!["Enter", "ArrowDown", "ArrowUp"].includes(e.key) || e.altKey || e.ctrlKey) return;
    e.preventDefault();
    if (e.key === "Enter") {
      onOpen(bastions[i]!.id);
      return;
    }
    const next = bastions[i + (e.key === "ArrowDown" ? 1 : -1)];
    if (next) listRef.current?.querySelector<HTMLElement>(`[data-id="${next.id}"]`)?.focus();
  };
  return (
    <>
      <ListHead
        tabs={tabs}
        action={
          <button ref={addRef} type="button" className="hold-conn-button hold-bast-add" data-primary disabled={locked} onClick={onAdd}>
            Ajouter un bastion
          </button>
        }
      />
      <div ref={listRef} role="tabpanel" id={panel} aria-labelledby={`${panel}-bastions`} className="hold-bast">
        <p className="hold-bast-what">{WHAT_IS}</p>
        {bastions.map((b, i) => {
          const leads = connections.filter((c) => b.usedBy.includes(c.id));
          return (
            <div key={b.id} role="group" aria-label={b.name} className="hold-conn-card-list hold-bast-block">
              <button
                type="button"
                data-id={b.id}
                tabIndex={b.id === tabStop ? 0 : -1}
                className="hold-conn-row"
                onFocus={() => setStop(b.id)}
                onClick={() => onOpen(b.id)}
                onKeyDown={(e) => onRowKey(e, i)}
              >
                <span className="hold-conn-icon">
                  <BastionIcon />
                </span>
                <span className="hold-conn-text">
                  <span className="hold-conn-name">{b.name}</span>
                  <span className="hold-conn-addr">{b.address}</span>
                </span>
                <span className="hold-bast-auth">{AUTH_NAMES[b.auth]}</span>
                <GoIcon />
              </button>
              <div className="hold-bast-leads">
                <span>{leads.length > 0 ? "Mène à" : "Aucune connexion ne passe par lui."}</span>
                {/* (the address tells two of the same name apart) */}
                {leads.map((c) => (
                  <button key={c.id} type="button" title={c.address} onClick={() => onConnection(c.id, b.id)}>
                    {c.name}
                  </button>
                ))}
              </div>
            </div>
          );
        })}
      </div>
    </>
  );
}

/**
 * A bastion's fields and its test, the same in « Ajouter un bastion » and at right.
 * @param id - The saved bastion; `null` for a new one.
 * @param trial - The snapshot's test: this form's once it asked for one.
 * @returns The form's state and what changes it.
 */
function useBastion(id: string | null, trial: BastionTrialView | null) {
  const [draft, setDraft] = useState<BastionDraft | null>(id === null ? BLANK : null);
  const [password, setPassword] = useState("");
  const [refusals, setRefusals] = useState<FieldError[]>([]);
  // how many times Rust refused the form: the keyboard goes to the first field each time
  const [refused, setRefused] = useState(0);
  const [line, setLine] = useState<string | null>(null);
  // « Tester » was asked by this form, and nothing it tried has changed since
  const [asked, setAsked] = useState(false);

  const letGo = useCallback(() => {
    setAsked(false);
    send("bastion_test_clear", intents.bastionTestClear());
  }, []);
  // the form closed: its test goes, with the secret typed in it
  useEffect(() => () => send("bastion_test_clear", intents.bastionTestClear()), []);

  const form = () => ({ ...(id === null ? {} : { id }), ...(draft ?? BLANK) });
  const typed = () => (draft?.auth === "password" && password !== "" ? password : null);
  const own = asked ? trial : null;
  const giveUp = () => {
    letGo();
    setLine(TEST_CANCELLED);
  };
  return {
    draft,
    setDraft,
    password,
    setPassword,
    refusals,
    refused,
    /** What Rust refused. */
    refuse: (list: FieldError[]) => {
      setRefusals(list);
      setRefused((n) => n + 1);
    },
    clearRefusals: () => setRefusals([]),
    setLine,
    form,
    typed,
    letGo,
    /** Of this form's test: its question, its button, whether it goes on, whether it ended. */
    question: own?.question ?? null,
    button: own?.trial.button ?? "Tester",
    busy: Boolean(own?.trial.busy),
    ended: Boolean(own?.trial.line),
    /** The result line: of « Appliquer », else of the test. */
    said: line ?? (own?.trial.line ? alertText(own.trial.line) : null),
    failed: line === null && Boolean(own?.trial.failed),
    /** Fields changed. */
    set: (patch: Partial<BastionDraft>) => {
      setDraft((d) => d && { ...d, ...patch });
      if (patch.auth !== undefined && patch.auth !== "password") setPassword(""); // (only « Mot de passe » sends one)
      setRefusals((r) => r.filter((e) => !(e.field in patch)));
      setLine(null);
      // (neither the name nor « Retenir … » is tried: the secret the test took is still this form's to keep)
      if ("address" in patch || "auth" in patch || "key" in patch) letGo();
    },
    /** The password typed. */
    type: (next: string) => {
      setPassword(next);
      setLine(null);
      letGo();
    },
    /** « Tester ». */
    test: () => {
      setLine(null);
      setAsked(true);
      send("bastion_test", intents.bastionTest(form(), typed()));
    },
    /** « Annuler » in the test's question. */
    giveUp,
  };
}

/**
 * How a bastion's form is reached: asked as it opens, then 300 ms after its address or its name changed. An answer for an
 * older form is ignored.
 * @param draft - The fields.
 * @returns What Rust says of it, `null` until known.
 */
function useReached({ name, address }: BastionDraft): RouteView | null {
  const [said, setSaid] = useState<{ address: string; view: RouteView | null } | null>(null);
  const opened = useRef(false);
  useEffect(() => {
    let live = true;
    const ask = () =>
      void intents
        .bastionRoute({ name, address })
        .then((view) => live && setSaid({ address, view }))
        .catch((error: unknown) => {
          console.error("bastion_route failed", error);
          if (live) setSaid(null);
        });
    const timer = opened.current ? setTimeout(ask, ROUTE_WAIT) : undefined;
    if (!opened.current) ask();
    opened.current = true;
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [name, address]);
  // (what was said of another address is not said of this one)
  return said?.address === address ? said.view : null;
}

/**
 * The keyboard on the first refused field, each time Rust refuses the form.
 * @param box - What holds the fields.
 * @param refused - How many times it did.
 */
function useRefusedFocus(box: RefObject<HTMLElement | null>, refused: number): void {
  useEffect(() => {
    if (refused > 0) box.current?.querySelector<HTMLElement>("[aria-invalid]")?.focus();
  }, [box, refused]);
}

/**
 * A bastion's fields: a new one's in « Ajouter un bastion »; a saved one's under its name, with « Supprimer… », in the
 * cards « Serveur » and « Identification » with the host's key, then the connections that go through it.
 * @param props - `draft`; `isNew`; `password`, typed; `kept`, Windows keeps one for this bastion; `locked`; `refusals`;
 * `onSet`; `onPassword`; `saved`, for a saved one: `name`, as saved, `hostKey` (`null`: not checked), `usedBy`, its
 * connections, `onOpen` one of them, `onRemove`.
 * @returns The fields.
 */
export function BastionForm({
  draft,
  isNew,
  password,
  kept = false,
  locked = false,
  refusals,
  onSet,
  onPassword,
  saved,
}: {
  draft: BastionDraft;
  isNew: boolean;
  password: string;
  kept?: boolean;
  locked?: boolean;
  refusals: readonly FieldError[];
  onSet: (patch: Partial<BastionDraft>) => void;
  onPassword: (password: string) => void;
  saved?: {
    name: string;
    hostKey: HostKey | null;
    usedBy: readonly ConnectionView[];
    onOpen: (id: string) => void;
    onRemove: () => void;
  };
}) {
  const refusal = (field: FormField) => refusals.find((r) => r.field === field)?.text;
  const name = refusal("name");
  const reached = useReached(draft);
  const address = refusal("address") ?? reached?.line;
  const id = useId();
  const nameRow = (
    <FormRow label="Nom" hint={name} hintId={`${id}n`} refused>
      <input
        className="hold-set-input hold-conn-input"
        aria-label="Nom"
        aria-invalid={name ? true : undefined}
        aria-describedby={name ? `${id}n` : undefined}
        value={draft.name}
        disabled={locked}
        onChange={(e) => onSet({ name: e.target.value })}
      />
    </FormRow>
  );
  const addressRow = (
    <FormRow
      label="Adresse"
      hint={address ?? (reached?.program ? <ByProgram program={reached.program} /> : ADDRESS_HINT)}
      hintId={`${id}a`}
      refused={Boolean(address)}
    >
      <input
        className="hold-set-input hold-conn-input"
        data-mono
        aria-label="Adresse"
        aria-invalid={address ? true : undefined}
        aria-describedby={`${id}a`}
        placeholder={isNew ? ADDRESS_EXAMPLE : undefined}
        value={draft.address}
        disabled={locked}
        onChange={(e) => onSet({ address: e.target.value })}
      />
    </FormRow>
  );
  const signIn = (
    <SignInRows
      auth={draft.auth}
      keyPath={draft.key}
      remember={draft.remember}
      keepsPassphrase
      password={password}
      kept={kept}
      locked={locked}
      onSet={onSet}
      onPassword={onPassword}
    />
  );
  if (!saved)
    return (
      <div className="hold-conn-grid">
        {nameRow}
        {addressRow}
        {signIn}
      </div>
    );
  return (
    <>
      <div className="hold-conn-head">
        <h1 className="hold-conn-title">{draft.name || saved.name}</h1>
        <button type="button" className="hold-conn-button" data-quiet disabled={locked} onClick={saved.onRemove}>
          Supprimer…
        </button>
      </div>
      <FormCard title="Serveur">
        {nameRow}
        {addressRow}
      </FormCard>
      <FormCard title="Identification">
        {signIn}
        <HostKeyRow hostKey={saved.hostKey} />
      </FormCard>
      <FormCard title="Connexions qui passent par lui">
        {saved.usedBy.length === 0 && <p className="hold-bast-free">Aucune pour l’instant.</p>}
        {saved.usedBy.map((c) => (
          <button key={c.id} type="button" className="hold-conn-row" onClick={() => saved.onOpen(c.id)}>
            <KindIcon kind={c.kind} />
            <span className="hold-conn-text">
              <span className="hold-conn-name">{c.name}</span>
              <span className="hold-conn-addr">{c.address}</span>
            </span>
            <GoIcon />
          </button>
        ))}
      </FormCard>
    </>
  );
}

/**
 * The line under a bastion's fields: « Tester », what it says, and the buttons at right.
 * @param props - `form`, from `useBastion`; `rest`, the line before « Tester »; `locked`; `testRef`, set to « Tester »;
 * `children`, the buttons.
 * @returns The bar.
 */
function BastionBar({
  form,
  rest,
  locked,
  testRef,
  children,
}: {
  form: ReturnType<typeof useBastion>;
  rest: string;
  locked: boolean;
  testRef: RefObject<HTMLButtonElement | null>;
  children: ReactNode;
}) {
  const status = form.said ?? rest;
  return (
    <div className="hold-conn-bar">
      {/* (greyed while it goes on, but the keyboard stays on it: without it, Échap would be the window's) */}
      <button
        ref={testRef}
        type="button"
        className="hold-conn-button"
        disabled={locked}
        aria-disabled={form.busy || undefined}
        onClick={() => !form.busy && form.test()}
      >
        {form.button}
      </button>
      <span className="hold-conn-status" role="status" data-failed={form.failed || undefined} title={status || undefined}>
        {status}
      </span>
      <span className="hold-conn-actions">{children}</span>
    </div>
  );
}

/**
 * The question of a bastion's test, over the form or the window that asked for it: the panes' own window. Its keys stay in
 * it; once it is gone, the keyboard is back on « Tester ».
 * @param props - `question`; `onCancel`; `back`, what takes the keyboard after it.
 * @returns The window.
 */
function TestQuestion({ question, onCancel, back }: { question: RemoteQuestion; onCancel: () => void; back: RefObject<HTMLButtonElement | null> }) {
  useEffect(() => () => back.current?.focus(), [back]);
  const answer = (secret: string | null) => send("bastion_test_answer", intents.bastionTestAnswer(question.attempt, secret));
  return (
    <div
      onKeyDown={(e) => {
        e.stopPropagation();
        tabWithin(e.currentTarget, e);
      }}
    >
      <RemoteQuestionDialog question={question} onSubmit={answer} onTrust={() => answer(null)} onCancel={onCancel} />
    </div>
  );
}

/** Once the window that calls it is gone, the keyboard is back where it was. */
function useFocusBack(): void {
  useLayoutEffect(() => {
    const before = document.activeElement;
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
}

/**
 * « Ajouter un bastion » (mockup, scene `ajouter`), over the list it was asked from. Its refusals
 * are under its fields; the questions of its test come over it.
 * @param props - `trial`, the snapshot's test; `onAdded`, with the new bastion; `onClose`, « Annuler » or Échap.
 * @returns The window.
 */
export function AddBastionDialog({
  trial,
  onAdded,
  onClose,
}: {
  trial: BastionTrialView | null;
  onAdded: (id: string) => void;
  onClose: () => void;
}) {
  const form = useBastion(null, trial);
  const [sending, setSending] = useState(false);
  const titleId = useId();
  const boxRef = useRef<HTMLDivElement>(null);
  const testRef = useRef<HTMLButtonElement>(null);
  const live = useRef(true);
  useFocusBack();
  useEffect(() => {
    live.current = true;
    boxRef.current?.querySelector<HTMLElement>("input")?.focus();
    return () => {
      live.current = false;
    };
  }, []);
  useRefusedFocus(boxRef, form.refused);
  const add = () => {
    if (sending) return;
    setSending(true);
    intents
      .bastionCreate(form.form(), form.typed())
      .then((answer) => {
        if (!live.current) return;
        if (answer?.id) onAdded(answer.id);
        else if (answer) form.refuse(answer.refusals);
      })
      .catch((error: unknown) => console.error("bastion_create failed", error))
      .finally(() => live.current && setSending(false));
  };
  const close = () => {
    if (!sending) onClose();
  };
  return (
    <>
      <div className="hold-set-veil" onMouseDown={keepFocus}>
        <div
          ref={boxRef}
          role="dialog"
          aria-modal="true"
          aria-labelledby={titleId}
          className="hold-set-dialog hold-bast-dialog"
          onKeyDown={(e) => {
            e.stopPropagation();
            if (!tabWithin(e.currentTarget, e)) modalKey(e, close, add);
          }}
        >
          <div className="hold-set-dialog-head">
            <span id={titleId} className="hold-set-dialog-title">
              Ajouter un bastion
            </span>
            <span className="hold-set-dialog-text">Il restera dans la liste, pour vos autres connexions.</span>
          </div>
          <div className="hold-set-dialog-body hold-bast-dialog-body">
            <BastionForm
              draft={form.draft ?? BLANK}
              isNew
              password={form.password}
              refusals={form.refusals}
              onSet={form.set}
              onPassword={form.type}
            />
          </div>
          <BastionBar form={form} rest="" locked={false} testRef={testRef}>
            <button type="button" className="hold-conn-button" onClick={close}>
              Annuler
            </button>
            <button type="button" className="hold-conn-button" data-primary aria-disabled={sending || undefined} onClick={add}>
              Ajouter
            </button>
          </BastionBar>
        </div>
      </div>
      {form.question && <TestQuestion key={form.question.kind} question={form.question} onCancel={form.giveUp} back={testRef} />}
    </>
  );
}

/**
 * Reads what `bastion_form` answers.
 * @param form - The answer.
 * @returns The fields, whether Windows keeps the password, and the host's key.
 */
function read(form: Record<string, unknown>): { draft: BastionDraft; keeps: boolean; hostKey: HostKey | null } {
  const text = (k: string) => (typeof form[k] === "string" ? (form[k] as string) : "");
  const keeps = form.keeps as { password?: unknown } | null | undefined;
  return {
    draft: {
      name: text("name"),
      address: text("address"),
      auth: form.auth === "key" || form.auth === "password" ? form.auth : "agent",
      key: text("key"),
      remember: form.remember !== false,
    },
    keeps: keeps?.password === true,
    hostKey: isHostKey(form.hostKey) ? form.hostKey : null,
  };
}

/**
 * A saved bastion's page (mockup, scene `gerer`): its fields, « Tester », « Annuler », « Appliquer », and « Supprimer… ».
 * @param props - `id`; `name`, as saved; `top`, the way back, over its fields; `usedBy`, its connections; `trial`, the
 * snapshot's test; `locked`; `handle`, set to what Connexions asks before leaving; `onOpen`, a connection that goes
 * through it; `onCancel`, « Annuler »: what is typed is dropped; `onGone`, once it is deleted.
 * @returns The fields and their bar.
 */
export function BastionPane({
  id,
  name,
  top,
  usedBy,
  trial,
  locked,
  handle,
  onOpen,
  onCancel,
  onGone,
}: {
  id: string;
  name: string;
  top: ReactNode;
  usedBy: readonly ConnectionView[];
  trial: BastionTrialView | null;
  locked: boolean;
  handle: MutableRefObject<BastionHandle | null>;
  onOpen: (id: string) => void;
  onCancel: () => void;
  onGone: () => void;
}) {
  const form = useBastion(id, trial);
  const { draft, setDraft, ended } = form;
  const [saved, setSaved] = useState<ReturnType<typeof read> | null>(null);
  const [deleting, setDeleting] = useState<BastionDelete | null>(null);
  const testRef = useRef<HTMLButtonElement>(null);
  const fieldsRef = useRef<HTMLDivElement>(null);
  useRefusedFocus(fieldsRef, form.refused);
  const busy = useRef(false);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  /**
   * Reads the bastion as saved. The fields shown stay as they are, but `applied`, those Rust has just taken: they come
   * back as it wrote them (`:22` left out).
   */
  const load = useCallback(
    (applied?: BastionDraft) => {
      intents
        .bastionForm(id)
        .then((answer) => {
          if (!live.current || !answer) return;
          const now = read(answer);
          setSaved(now);
          setDraft((d) => (d === null || d === applied ? now.draft : d));
        })
        .catch((error: unknown) => console.error("bastion_form failed", error));
    },
    [id, setDraft],
  );
  // (again once a test ended: a key trusted in it is the one to show)
  useEffect(() => load(), [load, ended]);

  const dirty = draft !== null && saved !== null && (form.password !== "" || JSON.stringify(draft) !== JSON.stringify(saved.draft));
  // the fields as they are when an answer comes, not as they were sent
  const typed = useRef({ draft, password: form.password });
  typed.current = { draft, password: form.password };

  const answered = (answer: BastionAnswer | null, password: string, then?: () => void) => {
    // (left meanwhile: what comes next was already chosen)
    if (!answer || !live.current) return;
    if (answer.gone) return onGone();
    if (answer.refusals.length > 0) return form.refuse(answer.refusals);
    if (saved && draft) {
      setSaved({ ...saved, draft });
      form.setPassword((now) => (now === password ? "" : now)); // (the one sent, not one typed since)
      form.letGo();
      form.setLine(answer.line);
      load(draft);
    }
    // (changed since it was sent: the way out would drop it without a question; the page stays)
    const now = typed.current;
    if (JSON.stringify(now.draft) === JSON.stringify(draft) && now.password === password) then?.();
  };
  const submit = (then?: () => void) => {
    if (!draft || locked || busy.current) return;
    busy.current = true;
    intents
      .bastionApply(id, form.form(), form.typed())
      .then((answer) => answered(answer, form.password, then))
      .catch((error: unknown) => console.error("bastion_apply failed", error))
      .finally(() => {
        busy.current = false;
      });
  };
  handle.current = { dirty, submit };

  if (!draft || !saved) return <div className="hold-conn-scroll">{top}</div>;
  const remove = () =>
    void intents
      .bastionDeleteQuestion(id)
      .then((question) => live.current && setDeleting(question))
      .catch((error: unknown) => console.error("bastion_delete_question failed", error));
  // (the key and the password kept are those of the address as saved)
  const same = draft.address === saved.draft.address;
  return (
    <>
      <div ref={fieldsRef} className="hold-conn-scroll">
        {top}
        <BastionForm
          draft={draft}
          isNew={false}
          password={form.password}
          kept={saved.keeps && same}
          locked={locked}
          refusals={form.refusals}
          onSet={form.set}
          onPassword={form.type}
          saved={{ name, hostKey: same ? saved.hostKey : null, usedBy, onOpen, onRemove: remove }}
        />
      </div>
      <BastionBar form={form} rest={NOT_TESTED} locked={locked} testRef={testRef}>
        <button type="button" className="hold-conn-button" onClick={onCancel}>
          Annuler
        </button>
        <button type="button" className="hold-conn-button" data-primary disabled={locked || !dirty} onClick={() => submit()}>
          Appliquer
        </button>
      </BastionBar>
      {form.question && (
        <TestQuestion
          key={form.question.kind}
          question={form.question}
          onCancel={() => {
            form.giveUp();
            load(); // (a key may have been trusted before)
          }}
          back={testRef}
        />
      )}
      {deleting && (
        <BastionDeleteDialog
          name={name}
          question={deleting}
          onClose={() => setDeleting(null)}
          onDelete={() => {
            send("bastion_delete", intents.bastionDelete(id));
            onGone();
          }}
        />
      )}
    </>
  );
}

/**
 * « Supprimer… » on a bastion (mockup, scene `supprimer`): refused with the names of the connections that go through it,
 * and « Fermer »; else Rust's question, « Annuler » having the keyboard and « Supprimer » in red, as for a connection.
 * @param props - `name`; `question`, Rust's; `onClose`; `onDelete`.
 * @returns The window.
 */
function BastionDeleteDialog({
  name,
  question,
  onClose,
  onDelete,
}: {
  name: string;
  question: BastionDelete;
  onClose: () => void;
  onDelete: () => void;
}) {
  const titleId = useId();
  const closeRef = useRef<HTMLButtonElement>(null);
  useFocusBack();
  useEffect(() => closeRef.current?.focus(), []);
  const used = question.kind === "used" ? question.names : null;
  return (
    <div className="hold-modal-backdrop" onMouseDown={keepFocus} onClick={keepRun}>
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="hold-modal"
        onKeyDown={(e) => {
          e.stopPropagation();
          if (!tabWithin(e.currentTarget, e)) modalKey(e, onClose);
        }}
      >
        <div id={titleId} className="hold-modal-title">
          {used ? `« ${name} » est utilisé` : `Supprimer « ${name} » ?`}
        </div>
        <div className="hold-modal-text">
          {question.kind === "used"
            ? `${question.names.length > 1 ? "Ces connexions passent" : "Cette connexion passe"} par lui : ${question.names.join(", ")}. Choisissez-${question.names.length > 1 ? "leur" : "lui"} un autre bastion, ou aucun, avant de le supprimer.`
            : question.text}
        </div>
        <div className="hold-modal-buttons">
          <button ref={closeRef} type="button" className={used ? "hold-modal-button is-primary" : "hold-modal-button"} onClick={onClose}>
            {used ? "Fermer" : "Annuler"}
          </button>
          {!used && (
            <button type="button" className="hold-modal-button is-danger" onClick={onDelete}>
              Supprimer
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
