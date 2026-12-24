import { useCallback, useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import { indexAddDrive, indexRetry, intents, searchLeave, searchPick, searchStep, searchText } from "../lib/ipc";
import { send } from "../lib/send";
import { middle } from "../lib/middle";
import type { IndexNotice, SearchView } from "../lib/snapshot";
import { useWindowWidth } from "../lib/windowWidth";
import { SearchResults } from "./SearchResults";

/** Under this width of the window, the field is a magnifier that opens it (spec of lot 5). */
export const NARROW_WINDOW = 960;

/** The most characters of the scope's name (a folder's may be long). */
const SCOPE_CHARS = 18;

/** What the window does with the field. */
export interface SearchFieldHandle {
  /** Ctrl F: the cursor in the field, its text selected. */
  focus: () => void;
  /** The keyboard back to the pane. */
  leave: () => void;
  /** The text field, for the keyboard: a key pressed there is the search's. */
  field: () => HTMLInputElement | null;
}

/** The magnifier, in the field and as its stand-in. */
function Magnifier() {
  return (
    <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" className="hold-search-glass">
      <circle cx="11" cy="11" r="7" />
      <path d="M20 20l-3.5-3.5" />
    </svg>
  );
}

/**
 * Ctrl F's field in the title bar (spec of lot 5, part 1; mockup
 * `docs/mockups/lot-5/Recherche.dc.html`): 280 px, 480 with the cursor, 28 px high, the
 * magnifier, the placeholder, `Ctrl F` in gray; the index's state in its tooltip. Under 960 px of
 * window, a 32 px magnifier that opens it. With the cursor, the list of results falls under it, and
 * a pill before the text says where it searches: the open folder, or « Partout »; a click on it
 * changes that, as Tab does.
 *
 * Rust holds the text: each change is sent (`search_text`) and the field shows what it types at
 * once; a text Rust sets itself (Échap empties it, a past search taken again) replaces it. The
 * keys of the list go through the window's keyboard (context `search`). Losing the keyboard (a
 * click elsewhere) closes the list and keeps the text; Rust closing it (Entrée, Échap) takes
 * the keyboard back from the field.
 * @param props - `view`, the search or `null`; `tip`, the index's state; `ref`, the handle.
 * @returns The field, or the magnifier.
 */
export function SearchField({ view, tip, ref }: { view: SearchView | null; tip: string; ref?: Ref<SearchFieldHandle> | undefined }) {
  const input = useRef<HTMLInputElement>(null);
  const open = view?.open ?? false;
  const openNow = useRef(open);
  openNow.current = open;
  const [text, setText] = useState(view?.text ?? "");
  // the texts sent that Rust has not shown yet
  const pending = useRef<string[]>([]);
  const rustText = view?.text ?? "";
  useLayoutEffect(() => {
    const at = pending.current.indexOf(rustText);
    if (at >= 0) {
      // (an echo of what was typed: the field may be ahead of it)
      pending.current.splice(0, at + 1);
      return;
    }
    // a text of Rust's own
    pending.current = [];
    setText(rustText);
  }, [rustText]);
  // the field has the cursor, for the window under 960 px
  const [focused, setFocused] = useState(false);
  const narrow = useWindowWidth() < NARROW_WINDOW;
  const select = useRef(false);
  const focus = useCallback(() => {
    select.current = true;
    setFocused(true);
    const field = input.current;
    if (field) {
      field.focus();
      field.select();
      select.current = false;
    }
  }, []);
  // (under 960 px the field is drawn once asked for: it takes the cursor then)
  useLayoutEffect(() => {
    if (select.current && input.current) {
      input.current.focus();
      input.current.select();
      select.current = false;
    }
  });
  useLayoutEffect(() => {
    if (!open && input.current && document.activeElement === input.current) input.current.blur();
  }, [open]);
  useImperativeHandle(ref, () => ({ focus, leave: () => input.current?.blur(), field: () => input.current }), [focus]);
  const onFocus = () => {
    setFocused(true);
    if (!openNow.current) send("act", intents.act("searchEverywhere", 1, 1));
  };
  const onBlur = () => {
    setFocused(false);
    if (openNow.current) send("search_leave", searchLeave());
  };
  const onChange = (next: string) => {
    setText(next);
    pending.current.push(next);
    send("search_text", searchText(next));
  };
  const onNotice = (notice: IndexNotice) => {
    if (notice.kind === "retry") send("index_retry", indexRetry(notice.letter));
    else send("index_add_drive", indexAddDrive(notice.letter));
  };
  const wide = focused || open;
  if (narrow && !wide) {
    return (
      <button type="button" className="hold-search-magnifier" aria-label="Rechercher" title={tip || undefined} onClick={focus}>
        <Magnifier />
      </button>
    );
  }
  return (
    <div className={`hold-search${wide ? " is-open" : ""}`}>
      <div
        className="hold-search-field"
        title={tip || undefined}
        // (a press beside the text keeps the cursor in the field, or puts it there)
        onMouseDown={(event) => {
          if (event.target === input.current) return;
          event.preventDefault();
          if (document.activeElement !== input.current) input.current?.focus();
        }}
      >
        <Magnifier />
        {view && open && (
          <button
            type="button"
            tabIndex={-1}
            className="hold-search-scope"
            aria-label={`Portée : ${view.scope.label}`}
            title={view.scope.path ?? (tip || undefined)}
            onClick={() => send("act", intents.act("searchScope", 1, 1))}
          >
            {middle(view.scope.label, SCOPE_CHARS)}
          </button>
        )}
        <input
          ref={input}
          type="text"
          role="searchbox"
          aria-label="Rechercher"
          placeholder={view?.open && view.scope.everywhere ? "Rechercher partout" : "Rechercher dans ce dossier"}
          spellCheck={false}
          autoComplete="off"
          value={text}
          onChange={(event) => onChange(event.target.value)}
          onFocus={onFocus}
          onBlur={onBlur}
        />
        <span className="hold-search-kbd">Ctrl F</span>
      </div>
      {view && open && (view.text.trim() !== "" || view.history.length > 0) && (
        <SearchResults
          view={view}
          onPick={(index) => send("search_pick", searchPick(index))}
          onStep={(delta) => send("search_step", searchStep(delta))}
          onNotice={onNotice}
          onContent={() => send("act", intents.act("advancedSearchContent", 1, 1))}
        />
      )}
    </div>
  );
}
