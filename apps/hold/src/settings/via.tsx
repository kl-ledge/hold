import { useEffect, useId, useRef, useState, type MutableRefObject } from "react";
import { intents } from "../lib/ipc";
import type { BastionView, RouteView } from "../lib/snapshot";
import { Combo, type ComboOption } from "./combo";
import { BastionIcon, FormRow, Mono } from "./formParts";

/** The bastion chosen is no longer in the list, as Rust writes it in the connections' list. */
const GONE = "Bastion introuvable";
/** The choice of no bastion. */
const DIRECT = "Aucun, connexion directe";
/** The same while a program of `~/.ssh/config` or the PC's proxy reaches the server: not directly. */
const NO_BASTION = "Aucun bastion";
/** The same while `~/.ssh/config` names one, before its address. */
const CONFIG = "Selon ~/.ssh/config";
/** Under the field without a bastion (spec « Bastion »). */
const NONE_HINT = "Vide : Hold se connecte directement au serveur.";
/** Under the whole list, and under the field while its text is no choice yet. */
const MAKE_HINT = "Pour un nouveau bastion, tapez utilisateur@serveur.";
/** An address left in the field, unknown. */
const NOT_YET = "Ce bastion n’existe pas encore : Entrée le crée.";
/** Another text, which no bastion has. */
const UNKNOWN = "Aucun bastion de ce nom. Tapez utilisateur@serveur pour en créer un.";
/** The list's values for « Aucun… » and « Créer le bastion… »: no bastion's id. */
const [NONE, CREATE] = ["", "+"];
/** How long after the last change of the address the way is asked again, in milliseconds. */
export const ROUTE_WAIT = 300;

/**
 * The sentence of a form whose host a program of `~/.ssh/config` reaches (`ProxyCommand`).
 * @param props - `program`, its file name.
 * @returns The sentence.
 */
export function ByProgram({ program }: { program: string }) {
  return (
    <>
      Passe par <Mono>{program}</Mono>, selon ~/.ssh/config.
    </>
  );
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
 * The way a connection's form goes: asked as the form opens, then 300 ms after its address or its bastion changed.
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
        .catch((error: unknown) => {
          console.error("connection_route failed", error);
          if (live) setRoute(null); // (the one before was another form's)
        });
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
 * What the text typed offers to make.
 * @param text - The text.
 * @returns `user@host` (the last at sign ends the user, as in Rust), or a host with a dot; `null` for none. Rust reads it:
 * a wrong port is its refusal.
 */
export function bastionAddress(text: string): string | null {
  const address = text.trim();
  return /^\S+@[^\s@]+$/.test(address) || /^[^\s@]+\.[^\s@]+$/.test(address) ? address : null;
}

/**
 * An address to compare, read as Rust does (`Bastion::parse_address`): no user is none, no port is 22, an IPv6 host with
 * or without its brackets; the host without case, the user as written.
 * @param text - The address.
 * @returns What two writings of one address share; `null` when it does not read.
 */
function addressKey(text: string): string | null {
  const address = text.trim();
  const at = address.lastIndexOf("@");
  if (at === 0) return null;
  const place = address.slice(at + 1);
  // (several « : » without brackets: all of it is the host, an IPv6 one)
  const m = /^\[([^\]]+)\](?::(\d+))?$/.exec(place) ?? /^([^:[\]]+)(?::(\d+))?$/.exec(place) ?? /^([^[\]]*:[^[\]]*:[^[\]]*)$/.exec(place);
  return m && JSON.stringify([address.slice(0, Math.max(at, 0)), m[1]?.toLowerCase(), Number(m[2] ?? 22)]);
}

/**
 * The choice a text stands for: the bastion with exactly that name, whatever the case, else that address (`addressKey`).
 * @param text - The text; empty, no bastion.
 * @param bastions - Those saved.
 * @param value - The one chosen: it stays when another has its address.
 * @returns Its id, `null` for no bastion, `undefined` when the text is no choice.
 */
export function bastionNamed(text: string, bastions: readonly BastionView[], value: string | null): string | null | undefined {
  const q = text.trim().toLowerCase();
  if (!q) return null;
  const key = addressKey(text);
  const at = key === null ? [] : bastions.filter((b) => addressKey(b.address) === key);
  return (bastions.find((b) => b.name.toLowerCase() === q) ?? at.find((b) => b.id === value) ?? at[0])?.id;
}

/** An icon of the list, drawn as the mockup's. */
const LineIcon = ({ d }: { d: string }) => (
  <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
    <path d={d} />
  </svg>
);

/**
 * « Bastion » (spec « Bastion »; mockup `reglages-connexions`, #A.3.p): the bastion a connection goes through, picked
 * by its name or its address, or made from an address typed. A text that is no choice yet is `waiting`; left there, it is
 * chosen when it is exactly a bastion, else it stays, refused. While Rust makes a bastion the text does not move, so it
 * waits until the answer; an answer that comes once the field is gone is for nobody.
 * @param props - `value`, the bastion chosen (`null` for none); `proxied`, the PC's proxy is the way without one; `route`, the way as Rust says it; `bastions`; `locked`;
 * `waiting`, `onWaiting`, `focusRef` and `onPick`, below.
 * @returns The line of the form.
 */
export function BastionField({
  value,
  proxied = false,
  route,
  bastions,
  locked,
  waiting,
  onWaiting,
  focusRef,
  onPick,
}: {
  value: string | null;
  proxied?: boolean;
  route: Route | null;
  bastions: readonly BastionView[];
  locked: boolean;
  /** The text typed that is no bastion chosen; `null` for none. The form sends nothing while there is one. */
  waiting: string | null;
  onWaiting: (text: string | null) => void;
  /** Set to what gives the field the keyboard, its refusal shown. */
  focusRef: MutableRefObject<(() => void) | null>;
  onPick: (id: string | null) => void;
}) {
  const hintId = useId();
  const fieldRef = useRef<HTMLInputElement>(null);
  // the text was left, or a button asked for it: what is wrong with it is said
  const [left, setLeft] = useState(false);
  // Rust's refusal of the bastion to make
  const [refusal, setRefusal] = useState<string | null>(null);
  // the bastion made here; `listed`, once the snapshot had it: before, it is not a removed one
  const [made, setMade] = useState<{ id: string; address: string; listed: boolean } | null>(null);
  const creating = useRef(false);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  const chosen = bastions.find((b) => b.id === value);
  if (made && !made.listed && bastions.some((b) => b.id === made.id)) setMade({ ...made, listed: true });
  const fresh = made !== null && made.id === value ? made : null;
  const address = chosen?.address ?? (fresh && !fresh.listed ? fresh.address : null);
  const gone = value !== null && address === null;
  const shown = value === null ? "" : (chosen?.name ?? address ?? GONE);
  const jump = route?.jump ?? null;
  const none = proxied || (route?.view.program && route.bastion === null) ? NO_BASTION : DIRECT;

  const choose = (id: string | null) => {
    setLeft(false);
    setRefusal(null);
    // (the choice already made: nothing changed, the test and its line stay)
    if (waiting !== null || id !== value) onWaiting(null);
    if (id !== value) onPick(id);
  };
  // (the answer's: the draft may have changed since it was asked)
  const chooseNow = useRef(choose);
  chooseNow.current = choose;

  const create = (typed: string) => {
    creating.current = true;
    setRefusal(null);
    intents
      .bastionCreateFrom(typed)
      .then((answer) => {
        if (!live.current) return;
        if (answer?.id) {
          setMade({ id: answer.id, address: typed, listed: false });
          chooseNow.current(answer.id);
        } else {
          setLeft(true);
          setRefusal(answer?.refusals[0]?.text ?? null);
        }
      })
      .catch((error: unknown) => {
        console.error("bastion_create_from failed", error);
        if (live.current) setLeft(true);
      })
      .finally(() => {
        creating.current = false;
      });
  };

  /** Chooses what the waiting text is exactly; else it stays, refused. */
  const settle = () => {
    if (waiting === null || creating.current) return;
    const id = bastionNamed(waiting, bastions, value);
    if (id === undefined) setLeft(true);
    else choose(id);
  };
  useEffect(() => {
    focusRef.current = () => {
      settle();
      fieldRef.current?.focus();
    };
    return () => {
      focusRef.current = null;
    };
  });

  const query = waiting?.trim().toLowerCase() ?? "";
  const exact = waiting === null ? value : bastionNamed(waiting, bastions, value);
  const toMake = waiting !== null && exact === undefined ? bastionAddress(waiting) : null;
  const options: ComboOption[] = bastions
    .filter((b) => b.name.toLowerCase().includes(query) || b.address.toLowerCase().includes(query) || b.id === exact)
    .map((b) => ({ value: b.id, text: b.name, detail: b.address, mono: true, icon: <BastionIcon /> }));
  if (!query)
    options.unshift({
      value: NONE,
      ...(jump === null ? { text: none } : { text: CONFIG, detail: jump, mono: true }),
      icon: <LineIcon d="M4 12h15M14 7l5 5-5 5" />,
    });
  if (toMake) options.push({ value: CREATE, text: `Créer le bastion ${toMake}`, icon: <LineIcon d="M12 5v14M5 12h14" /> });
  const active = exact !== undefined ? (exact ?? NONE) : toMake ? CREATE : (options[0]?.value ?? null);

  // (what Rust said of another choice is not said of this one)
  const wrong =
    waiting !== null
      ? left && exact === undefined && (refusal ?? (toMake ? NOT_YET : UNKNOWN))
      : route && route.bastion === value
        ? route.view.line
        : null;
  const hint =
    wrong ||
    (waiting !== null ? (
      MAKE_HINT
    ) : address !== null ? (
      `Hold passe par ${address}, puis ouvre le serveur.${fresh ? " Nouveau bastion, avec l’agent SSH : il se règle dans l’onglet Bastions." : ""}`
    ) : gone ? undefined : route && jump !== null ? (
      <>
        Votre fichier ~/.ssh/config fait déjà passer « {route.host} » par <Mono>{jump}</Mono> (ProxyJump). Hold fait pareil, sans rien régler ici.
      </>
    ) : route?.view.program && route.bastion === null ? (
      <ByProgram program={route.view.program} />
    ) : proxied ? undefined : (
      NONE_HINT
    ));
  return (
    <FormRow label="Bastion" hint={hint} hintId={hintId} refused={Boolean(wrong)}>
      <Combo
        label="Bastion"
        fieldRef={fieldRef}
        icon={<BastionIcon />}
        text={waiting ?? shown}
        whole={waiting === null}
        options={options}
        selected={active}
        placeholder={jump === null ? none : `${CONFIG} · ${jump}`}
        disabled={locked}
        refused={Boolean(wrong) || (gone && waiting === null)}
        clearLabel="Retirer le bastion"
        {...(!query ? { note: MAKE_HINT } : options.length === 0 ? { note: UNKNOWN } : {})}
        {...(hint && { describedBy: hintId })}
        onText={(text) => {
          if (creating.current) return;
          setLeft(false);
          setRefusal(null);
          onWaiting(text === shown ? null : text);
        }}
        onPick={(id) => {
          if (creating.current) return;
          if (id === CREATE) {
            if (toMake) create(toMake);
          } else choose(id === NONE ? null : id);
        }}
        {...(value !== null && { onClear: () => creating.current || choose(null) })}
        onLeave={settle}
        // (Entrée on a text left there: what it is exactly, or the bastion to make, never one that only looks like it)
        onEnter={waiting === null ? undefined : () => (toMake && !creating.current ? create(toMake) : settle())}
        onEscape={waiting === null ? undefined : () => creating.current || choose(value)}
      />
    </FormRow>
  );
}
