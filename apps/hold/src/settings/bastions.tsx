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
import { alertText, FormRow, HostKeyRow, isHostKey, Mono, SignInRows, type HostKey, type SshAuth } from "./formParts";

/** Under a bastion's address (mockup `bastions`). */
const ADDRESS_HINT = "Utilisateur, hôte et port (22 par défaut). Un nom de ~/.ssh/config marche aussi.";
/** The example in a new bastion's empty address. */
const ADDRESS_EXAMPLE = "utilisateur@bastion";
/** No bastion saved, and none chosen. */
const NO_BASTION = "Aucun bastion";
/** The bastion chosen is no longer in the list, as Rust writes it in the connections' list. */
const GONE = "Bastion introuvable";
/** The status of a saved bastion before « Tester ». */
const NOT_TESTED = "Pas encore testé.";
/** The question of the test given up. */
const TEST_CANCELLED = "Test annulé.";
/** Under « Passer par » (mockup). */
const VIA_NONE = "Pour un serveur qui ne se joint pas directement.";
const VIA_BASTION = "Hold ouvre d’abord le bastion, puis le serveur à travers lui. Le terminal (Ctrl Alt T) aussi.";
/** Under « Passer par », in refusal: a `ProxyJump` Hold cannot follow. */
const JUMP_UNREAD = "Le ProxyJump de ~/.ssh/config n’est pas lisible.";
const JUMP_MANY = "~/.ssh/config fait passer cet hôte par plusieurs bastions : Hold n’en suit qu’un.";
/** How long after the last change of the address the way is asked again, in milliseconds. */
const ROUTE_WAIT = 300;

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

/** The way a connection's form goes, and for which form Rust said it. */
export interface Route {
  /** The host asked about. */
  host: string;
  /** The bastion asked about; `null` for none. */
  bastion: string | null;
  /** What Rust said of it. */
  view: RouteView;
  /** The bastion of `~/.ssh/config`, followed while none is chosen here. */
  jump: string | null;
}

/**
 * The way an SFTP connection's form goes: asked as the form opens, then 300 ms after its address or its bastion changed.
 * An answer for an older form is ignored.
 * @param form - The form as sent; `null` while there is none, or for another kind.
 * @param listed - Its bastion is in the snapshot's list: asked again when that changes.
 * @returns The way, `null` until known.
 */
export function useRoute(form: Record<string, unknown> | null, listed: boolean): Route | null {
  const [route, setRoute] = useState<Route | null>(null);
  const opened = useRef(false);
  const about = form && JSON.stringify([form.host, form.port, form.user, form.bastion, listed]);
  useEffect(() => {
    if (!form) {
      opened.current = false;
      setRoute(null);
      return;
    }
    let live = true;
    const bastion = typeof form.bastion === "string" ? form.bastion : null;
    const ask = () => {
      const alone = { ...form };
      delete alone.bastion;
      // (with a bastion chosen, Rust says nothing of ~/.ssh/config: asked without it, for the menu)
      Promise.all([intents.connectionRoute(form), bastion === null ? null : intents.connectionRoute(alone)])
        .then(([view, without]) => {
          if (live) setRoute(view && { host: String(form.host ?? ""), bastion, view, jump: (without ?? view).jump });
        })
        .catch((error: unknown) => console.error("connection_route failed", error));
    };
    const timer = opened.current ? setTimeout(ask, ROUTE_WAIT) : undefined;
    if (!opened.current) ask();
    opened.current = true;
    return () => {
      live = false;
      clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- asked again for another way only
  }, [about]);
  return route;
}

/**
 * « Passer par » (mockup `bastions`): the bastion an SFTP connection goes through, its menu and the sentence under it.
 * ↑ ↓ move, Entrée or a click picks, Échap closes the menu alone.
 * @param props - `value`, the bastion chosen (`null` for none); `route`, the way as Rust says it; `bastions`; `locked`;
 * `onPick`; `onAdd` and `onManage`, the menu's last two entries.
 * @returns The line of the form.
 */
export function ViaField({
  value,
  route,
  bastions,
  locked,
  onPick,
  onAdd,
  onManage,
}: {
  value: string | null;
  route: Route | null;
  bastions: readonly BastionView[];
  locked: boolean;
  onPick: (id: string | null) => void;
  onAdd: () => void;
  onManage: () => void;
}) {
  const [open, setOpen] = useState(false);
  if (open && locked) setOpen(false);
  const boxRef = useRef<HTMLSpanElement>(null);
  const fieldRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const menu = menuRef.current;
    (menu?.querySelector<HTMLElement>('[aria-checked="true"]') ?? menu?.querySelector<HTMLElement>("button"))?.focus();
    // (the form scrolls: all the menu in sight, not its first entry alone)
    menu?.scrollIntoView?.({ block: "nearest" });
    const away = (e: MouseEvent) => !boxRef.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  // (what Rust said of another choice is not said of this one)
  const said = route && route.bastion === value ? route.view : null;
  const chosen = bastions.find((b) => b.id === value);
  const jump = route?.jump ?? null;
  const none = jump === null ? { name: NO_BASTION, address: "" } : { name: "Selon ~/.ssh/config", address: jump };
  const gone = !chosen && Boolean(said?.gone);
  const shown = value === null ? none : (chosen ?? { name: gone ? GONE : "", address: "" });
  const refusal = said?.unread ? JUMP_UNREAD : said?.many ? JUMP_MANY : null;
  const sentence =
    value !== null ? (
      chosen && VIA_BASTION
    ) : route && jump !== null ? (
      <>
        Votre fichier ~/.ssh/config fait déjà passer « {route.host} » par <Mono>{jump}</Mono> (ProxyJump). Hold fait pareil, sans rien régler ici.
      </>
    ) : (
      VIA_NONE
    );

  /** Closes the menu, the keyboard back on the field, then does what was picked. */
  const act = (then: () => void) => {
    setOpen(false);
    fieldRef.current?.focus();
    then();
  };
  const onKey = (e: KeyboardEvent) => {
    if (!open) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) {
        e.preventDefault();
        if (!locked) setOpen(true);
      }
      return;
    }
    const items = [...(menuRef.current?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      items[(i + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      items[i]?.click();
    } else if (e.key === "Escape") {
      e.preventDefault();
      act(() => {});
    } else if (e.key === "Tab") act(() => {});
  };
  const entry = (id: string | null, b: { name: string; address: string }) => (
    <button
      key={id ?? ""}
      type="button"
      role="menuitemradio"
      aria-checked={id === value}
      tabIndex={-1}
      className="hold-menu-item"
      onClick={() => act(() => id !== value && onPick(id))}
    >
      <span aria-hidden="true" className="hold-via-mark">
        {id === value && "✓"}
      </span>
      <span className="hold-via-name">{b.name}</span>
      <span className="hold-via-address">{b.address}</span>
    </button>
  );
  const command = (mark: string, text: string, then: () => void) => (
    <button type="button" role="menuitem" tabIndex={-1} className="hold-menu-item" onClick={() => act(then)}>
      <span aria-hidden="true" className="hold-via-mark">
        {mark}
      </span>
      {text}
    </button>
  );
  return (
    <FormRow label="Passer par" hint={refusal ?? sentence} refused={refusal !== null}>
      <span ref={boxRef} className="hold-set-select-wrap hold-conn-wide" onKeyDown={onKey}>
        <button
          ref={fieldRef}
          type="button"
          aria-haspopup="menu"
          aria-expanded={open}
          aria-label="Passer par"
          disabled={locked}
          className="hold-set-select"
          data-refused={gone || undefined}
          onClick={() => setOpen(!open)}
        >
          {(value !== null || jump !== null) && <BastionIcon />}
          <span className="hold-via-name">{shown.name}</span>
          <span className="hold-via-address">{shown.address}</span>
          <Chevron />
        </button>
        {open && (
          <div ref={menuRef} role="menu" aria-label="Passer par" className="hold-menu hold-set-menu hold-via-menu">
            {entry(null, none)}
            {bastions.map((b) => entry(b.id, b))}
            <div role="separator" className="hold-menu-sep" />
            {command("+", "Ajouter un bastion…", onAdd)}
            {command("", "Gérer les bastions…", onManage)}
          </div>
        )}
      </span>
    </FormRow>
  );
}

/**
 * « Bastions » under the connections' list: its title, which folds it, « Ajouter… », and the bastions in their order.
 * ↑ ↓ go from a row to the next, Entrée opens the one that has the keyboard. Past four, they scroll here.
 * @param props - `bastions`; `folded`; `selected`, the one open at right; `locked`; `onSelect`; `onAdd`; `onFold`, with
 * the state wanted.
 * @returns The section.
 */
export function BastionsSection({
  bastions,
  folded,
  selected,
  locked,
  onSelect,
  onAdd,
  onFold,
}: {
  bastions: readonly BastionView[];
  folded: boolean;
  selected: string | null;
  locked: boolean;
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
        <button type="button" className="hold-bast-add" disabled={locked} onClick={onAdd}>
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
  return {
    draft,
    setDraft,
    password,
    setPassword,
    refusals,
    setRefusals,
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
    giveUp: () => {
      letGo();
      setLine(TEST_CANCELLED);
    },
  };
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
  const address = refusal("address");
  return (
    <>
      {!isNew && (
        <div className="hold-conn-head">
          <input
            className="hold-conn-title"
            aria-label="Nom"
            value={draft.name}
            disabled={locked}
            onChange={(e) => onSet({ name: e.target.value })}
          />
          <button type="button" className="hold-conn-button" data-quiet disabled={locked} onClick={saved?.onRemove}>
            Supprimer…
          </button>
        </div>
      )}
      {!isNew && name && <span className="hold-conn-refusal">{name}</span>}
      <div className="hold-conn-grid">
        {isNew && (
          <FormRow label="Nom" hint={name} refused>
            <input
              className="hold-set-input hold-conn-input"
              aria-label="Nom"
              aria-invalid={name ? true : undefined}
              value={draft.name}
              onChange={(e) => onSet({ name: e.target.value })}
            />
          </FormRow>
        )}
        <FormRow label="Adresse" hint={address ?? ADDRESS_HINT} refused={Boolean(address)}>
          <input
            className="hold-set-input hold-conn-input"
            data-mono
            aria-label="Adresse"
            aria-invalid={address ? true : undefined}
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
  const { refusals } = form;
  useEffect(() => {
    if (refusals.length > 0 && !boxRef.current?.contains(document.activeElement?.closest("[aria-invalid]") ?? null))
      boxRef.current?.querySelector<HTMLElement>("[aria-invalid]")?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- as Rust answers, not as one of them is mended
  }, [refusals.length > 0]);
  const add = () => {
    if (sending) return;
    setSending(true);
    intents
      .bastionCreate(form.form(), form.typed())
      .then((answer) => {
        if (!live.current) return;
        if (answer?.id) onAdded(answer.id);
        else if (answer) form.setRefusals(answer.refusals);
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
  const answered = (answer: BastionAnswer | null, then?: () => void) => {
    if (!answer) return;
    if (answer.gone) return onGone();
    if (answer.refusals.length > 0) return form.setRefusals(answer.refusals);
    if (live.current && saved && draft) {
      setSaved({ ...saved, draft });
      form.setPassword("");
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
      .then((answer) => answered(answer, then))
      .catch((error: unknown) => console.error("bastion_apply failed", error))
      .finally(() => {
        busy.current = false;
      });
  };
  handle.current = { dirty, submit };

  if (!draft || !saved) return null;
  const cancel = () => {
    setDraft(saved.draft);
    form.setPassword("");
    form.setRefusals([]);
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
      <div className="hold-conn-scroll">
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
            ? `${question.names.length > 1 ? "Ces connexions passent" : "Cette connexion passe"} par lui : ${question.names.join(", ")}. Choisissez-leur un autre bastion, ou aucun, avant de le supprimer.`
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

/** A bastion's icon (mockup): a shield, and the way through it. */
function BastionIcon() {
  return (
    <svg aria-hidden="true" className="hold-bast-icon" width="16" height="16" viewBox="0 0 24 24">
      <path d="M12 3l8 3v6c0 4.5-3.2 7.8-8 9-4.8-1.2-8-4.5-8-9V6z" />
      <path d="M8.5 12h7M13 9.5l2.5 2.5-2.5 2.5" />
    </svg>
  );
}

/** The chevron of a title that folds, and of a field that opens. */
function Chevron() {
  return (
    <svg aria-hidden="true" width="10" height="10" viewBox="0 0 10 10">
      <path d="M2 3.5l3 3 3-3" />
    </svg>
  );
}
