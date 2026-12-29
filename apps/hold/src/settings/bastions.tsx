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
import type { BastionAnswer, BastionDelete, BastionTrialView, BastionView, FieldError, FormField, RemoteQuestion, RouteView } from "../lib/snapshot";
import { RemoteQuestionDialog } from "../views/RemoteQuestionDialog";
import { keepFocus, keepRun, modalKey, tabWithin } from "../views/modalKeys";
import { alertText, BastionIcon, Chevron, FormRow, HostKeyRow, isHostKey, SignInRows, type HostKey, type SshAuth } from "./formParts";
import { ByProgram, NO_BASTION, ROUTE_WAIT } from "./via";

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
  /** Lets go of its test: « Ajouter un bastion », over it, has its own. */
  stopTest: () => void;
}

/**
 * « Bastions » under the connections' list: its title, which folds it, « Ajouter… », and the bastions in their order.
 * ↑ ↓ go from a row to the next, Entrée opens the one that has the keyboard. Past four, they scroll here.
 * @param props - `bastions`; `folded`; `selected`, the one open at right; `locked`; `addRef`, set to « Ajouter… »; `onSelect`; `onAdd`; `onFold`, with
 * the state wanted.
 * @returns The section.
 */
export function BastionsSection({
  bastions,
  folded,
  selected,
  locked,
  addRef,
  onSelect,
  onAdd,
  onFold,
}: {
  bastions: readonly BastionView[];
  folded: boolean;
  selected: string | null;
  locked: boolean;
  addRef?: RefObject<HTMLButtonElement | null>;
  onSelect: (id: string) => void;
  onAdd: () => void;
  onFold: (folded: boolean) => void;
}) {
  const listRef = useRef<HTMLDivElement>(null);
  const titleId = useId();
  // the keyboard follows once the row is chosen: after the answer to « pas appliqués », not under « Rester »
  const focusAfter = useRef<string | null>(null);
  useEffect(() => {
    if (selected === null) return;
    const row = listRef.current?.querySelector<HTMLElement>(`[data-id="${selected}"]`);
    row?.scrollIntoView?.({ block: "nearest" });
    if (focusAfter.current === selected) row?.focus();
    focusAfter.current = null;
  }, [selected, folded]);
  const onRowKey = (e: KeyboardEvent, i: number) => {
    const next = e.key === "Enter" ? bastions[i] : e.key === "ArrowDown" ? bastions[i + 1] : e.key === "ArrowUp" ? bastions[i - 1] : undefined;
    if (!["Enter", "ArrowDown", "ArrowUp"].includes(e.key) || e.altKey || e.ctrlKey) return;
    e.preventDefault();
    if (!next) return;
    focusAfter.current = next.id;
    onSelect(next.id);
  };
  return (
    <div className="hold-bast">
      <div className="hold-conn-cap hold-bast-head" data-folded={folded || undefined}>
        <button type="button" className="hold-bast-fold" aria-expanded={!folded} onClick={() => onFold(!folded)}>
          <Chevron />
          <span id={titleId}>Bastions</span>
          {folded && <span className="hold-bast-count">{bastions.length}</span>}
        </button>
        <button ref={addRef} type="button" className="hold-bast-add" disabled={locked} onClick={onAdd}>
          Ajouter…
        </button>
      </div>
      {!folded && bastions.length === 0 && <span className="hold-conn-none">{NO_BASTION}</span>}
      {!folded && bastions.length > 0 && (
        <div ref={listRef} role="listbox" aria-labelledby={titleId} className="hold-bast-rows">
          {bastions.map((b, i) => (
            <div
              key={b.id}
              role="option"
              aria-selected={b.id === selected}
              data-id={b.id}
              tabIndex={b.id === selected || (selected === null && i === 0) ? 0 : -1}
              className="hold-conn-row"
              onClick={() => onSelect(b.id)}
              onKeyDown={(e) => onRowKey(e, i)}
            >
              {/* (no handle: their order is that of « Ajouter »; its place kept, the names under the connections') */}
              <span aria-hidden="true" className="hold-conn-grip" />
              <span className="hold-conn-icon">
                <BastionIcon />
              </span>
              <span className="hold-conn-text">
                <span className="hold-conn-name">{b.name}</span>
                <span className="hold-conn-addr">{b.address}</span>
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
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
    /** Another form is about to test: a test that ended goes without a word. */
    stopTest: () => {
      if (own?.trial.line) letGo();
      else if (asked) giveUp();
    },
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
 * A bastion's fields: a new one's with « Nom » among them, in « Ajouter un bastion »; a saved one's under its title, with
 * « Supprimer… », the host's key and « Utilisé par ».
 * @param props - `draft`; `isNew`; `password`, typed; `kept`, Windows keeps one for this bastion; `locked`; `refusals`;
 * `onSet`; `onPassword`; `saved`, for a saved one: `hostKey` (`null`: not checked), `usedBy`, its connections, `onOpen`
 * one of them, `onRemove`.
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
  saved?: { hostKey: HostKey | null; usedBy: readonly { id: string; name: string }[]; onOpen: (id: string) => void; onRemove: () => void };
}) {
  const refusal = (field: FormField) => refusals.find((r) => r.field === field)?.text;
  const name = refusal("name");
  const reached = useReached(draft);
  const address = refusal("address") ?? reached?.line;
  const id = useId();
  const nameHint = { "aria-invalid": name ? true : undefined, "aria-describedby": name ? `${id}n` : undefined };
  return (
    <>
      {!isNew && (
        <div className="hold-conn-head">
          <input
            className="hold-conn-title"
            aria-label="Nom"
            {...nameHint}
            value={draft.name}
            disabled={locked}
            onChange={(e) => onSet({ name: e.target.value })}
          />
          <button type="button" className="hold-conn-button" data-quiet disabled={locked} onClick={saved?.onRemove}>
            Supprimer…
          </button>
        </div>
      )}
      {!isNew && name && (
        <span id={`${id}n`} className="hold-conn-refusal">
          {name}
        </span>
      )}
      <div className="hold-conn-grid">
        {isNew && (
          <FormRow label="Nom" hint={name} hintId={`${id}n`} refused>
            <input
              className="hold-set-input hold-conn-input"
              aria-label="Nom"
              {...nameHint}
              value={draft.name}
              onChange={(e) => onSet({ name: e.target.value })}
            />
          </FormRow>
        )}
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
        {saved && (
          <>
            <HostKeyRow hostKey={saved.hostKey} />
            <FormRow label="Utilisé par">
              <span className="hold-bast-used">
                {saved.usedBy.length === 0
                  ? "Aucune connexion"
                  : saved.usedBy.map((c) => (
                      <button key={c.id} type="button" onClick={() => saved.onOpen(c.id)}>
                        {c.name}
                      </button>
                    ))}
              </span>
            </FormRow>
          </>
        )}
      </div>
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
 * « Ajouter un bastion » (mockup, scene `ajouter`), over the form it was asked from, which does not change. Its refusals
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
 * A saved bastion at right (mockup, scene `gerer`): its fields, « Tester », « Annuler », « Appliquer », and « Supprimer… ».
 * @param props - `id`; `name`, as saved; `usedBy`, its connections; `trial`, the snapshot's test; `locked`; `handle`, set
 * to what Connexions asks before leaving; `onOpen`, a connection of « Utilisé par »; `onGone`, once it is deleted.
 * @returns The fields and their bar.
 */
export function BastionPane({
  id,
  name,
  usedBy,
  trial,
  locked,
  handle,
  onOpen,
  onGone,
}: {
  id: string;
  name: string;
  usedBy: readonly { id: string; name: string }[];
  trial: BastionTrialView | null;
  locked: boolean;
  handle: MutableRefObject<BastionHandle | null>;
  onOpen: (id: string) => void;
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
    then?.();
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
  handle.current = { dirty, submit, stopTest: form.stopTest };

  if (!draft || !saved) return null;
  const cancel = () => {
    setDraft(saved.draft);
    form.setPassword("");
    form.clearRefusals();
    form.setLine(null);
    form.letGo();
  };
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
        <BastionForm
          draft={draft}
          isNew={false}
          password={form.password}
          kept={saved.keeps && same}
          locked={locked}
          refusals={form.refusals}
          onSet={form.set}
          onPassword={form.type}
          saved={{ hostKey: same ? saved.hostKey : null, usedBy, onOpen, onRemove: remove }}
        />
      </div>
      <BastionBar form={form} rest={NOT_TESTED} locked={locked} testRef={testRef}>
        <button type="button" className="hold-conn-button" onClick={cancel}>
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
