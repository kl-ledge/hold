import type { CSSProperties } from "react";
import type { Steer } from "../lib/followCursor";
import { groupToggle } from "../lib/ipc";
import { send } from "../lib/send";
import { ROW_FOLDED, type Row, type TabId } from "../lib/snapshot";

/**
 * A group's header (« Regrouper par », lot 8, decision 217): the chevron, the label in bold, the count. A click folds or
 * opens it (`group_toggle`); the keys do it from the cursor (← folds, → opens, Entrée toggles).
 * @param props - `tab`, `row` its index, `cursor` the cursor is on it, `drawn` the header's row, `generation`, `steer`.
 * @returns The header.
 */
export function GroupHead({
  tab,
  row,
  cursor,
  drawn,
  generation,
  steer,
  style,
}: {
  tab: TabId;
  row: number;
  cursor: boolean;
  drawn: Row;
  generation: number;
  steer: Steer;
  /** Where it goes: the list's row, or a band of the Icons view. */
  style: CSSProperties;
}) {
  const folded = (drawn[6] & ROW_FOLDED) !== 0;
  return (
    <div
      role="option"
      aria-selected={false}
      aria-expanded={!folded}
      aria-current={cursor ? "true" : undefined}
      className={`hold-row hold-group-head${cursor ? " is-cursor" : ""}`}
      style={style}
      data-row={row}
      data-generation={generation}
      data-kind="group"
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        e.stopPropagation();
        steer.current++;
        send("group_toggle", groupToggle(tab, row));
      }}
    >
      <svg aria-hidden="true" className="hold-group-chevron" width="10" height="10" viewBox="0 0 10 10">
        <path d="M2 3.5l3 3 3-3" />
      </svg>
      <b className="hold-ellipsis">{drawn[0]}</b>
      <span className="hold-group-count">{drawn[2]}</span>
    </div>
  );
}
