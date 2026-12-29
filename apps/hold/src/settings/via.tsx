import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { intents } from "../lib/ipc";
import type { BastionView, RouteView } from "../lib/snapshot";
import { BastionIcon, Chevron, FormRow, Mono } from "./formParts";

/** No bastion saved, and none chosen. */
export const NO_BASTION = "Aucun bastion";
/** The bastion chosen is no longer in the list, as Rust writes it in the connections' list. */
const GONE = "Bastion introuvable";
/** Under « Passer par » (mockup `bastions`). */
const VIA_NONE = "Pour un serveur qui ne se joint pas directement.";
const VIA_BASTION = "Hold ouvre d’abord le bastion, puis le serveur à travers lui.";
const VIA_TERMINAL = " Le terminal (Ctrl Alt T) aussi.";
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
 * « Passer par » (mockup `bastions`): the bastion a connection goes through, its menu and the sentence under it.
 * ↑ ↓ move, Entrée or a click picks, Échap closes the menu alone.
 * @param props - `value`, the bastion chosen (`null` for none); `terminal`, Ctrl Alt T goes there too (SFTP); `route`, the way as Rust says it; `bastions`; `locked`;
 * `onPick`; `onAdd` and `onManage`, the menu's last two entries.
 * @returns The line of the form.
 */
export function ViaField({
  value,
  terminal,
  route,
  bastions,
  locked,
  onPick,
  onAdd,
  onManage,
}: {
  value: string | null;
  terminal: boolean;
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
  const id = useId();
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

  const chosen = bastions.find((b) => b.id === value);
  const jump = route?.jump ?? null;
  const none = jump === null ? { name: NO_BASTION, address: "" } : { name: "Selon ~/.ssh/config", address: jump };
  const gone = value !== null && !chosen;
  const shown = value === null ? none : (chosen ?? { name: GONE, address: "" });
  // (what Rust said of another choice is not said of this one)
  const refusal = route && route.bastion === value ? route.view.line : null;
  const sentence =
    value !== null ? (
      chosen && VIA_BASTION + (terminal ? VIA_TERMINAL : "")
    ) : route && jump !== null ? (
      <>
        Votre fichier ~/.ssh/config fait déjà passer « {route.host} » par <Mono>{jump}</Mono> (ProxyJump). Hold fait pareil, sans rien régler ici.
      </>
    ) : route?.view.program && route.bastion === null ? (
      <ByProgram program={route.view.program} />
    ) : (
      VIA_NONE
    );
  const hint = refusal ?? sentence;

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
    <FormRow label="Passer par" labelId={`${id}l`} hint={hint} hintId={`${id}h`} refused={refusal !== null}>
      <span ref={boxRef} className="hold-set-select-wrap hold-conn-wide" onKeyDown={onKey}>
        <button
          ref={fieldRef}
          type="button"
          aria-haspopup="menu"
          aria-expanded={open}
          aria-labelledby={`${id}l ${id}n ${id}a`}
          aria-describedby={hint ? `${id}h` : undefined}
          disabled={locked}
          className="hold-set-select"
          data-refused={gone || undefined}
          onClick={() => setOpen(!open)}
        >
          {(value !== null || jump !== null) && <BastionIcon />}
          <span id={`${id}n`} className="hold-via-name">
            {shown.name}
          </span>
          <span id={`${id}a`} className="hold-via-address">
            {shown.address}
          </span>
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
