import { useEffect, useId, useRef, useState } from "react";
import type { FlatTab } from "../lib/snapshot";

/** The keys the gray line names, drawn as keys. */
const KEYS = /(Ctrl B|Retour arrière|Échap)/;

/** A folder skipped, from the one the view started from: `2025\Scans privés`; whole when it is that one. */
const under = (root: string, path: string) => {
  const base = root.endsWith("\\") ? root : `${root}\\`;
  return path.toLowerCase().startsWith(base.toLowerCase()) ? path.slice(base.length) : path;
};

/**
 * A flat view's gray line, under the path (Ctrl B):
 * `Vue à plat · 19 fichiers dans 10 dossiers · Ctrl B ou Retour arrière pour revenir`, the thin coral bar over it while it reads. The count of the folders skipped is a button that
 * unfolds them, each with why. The end of the reading is announced once, not each file nor each mark.
 * @param props - `flat`, what Rust says of the view.
 * @returns The bar, the line and the folders skipped.
 */
export function FlatNote({ flat }: { flat: FlatTab }) {
  const [open, setOpen] = useState(false);
  const list = useId();
  const [said, setSaid] = useState("");
  // (what the line said when the reading ended: a mark made after does not say it again)
  const line = useRef("");
  line.current = [flat.title, flat.status, flat.skipped].filter(Boolean).join(" · ");
  useEffect(() => setSaid(flat.reading ? "" : line.current), [flat.reading]);
  return (
    <>
      {flat.reading && (
        <div role="progressbar" aria-label="Lecture en cours" className="hold-results-bar">
          <span />
        </div>
      )}
      <div role="note" aria-label="Vue à plat" className="hold-flat-note">
        <b>{flat.title}</b>
        {flat.reading ? " " : " · "}
        {flat.status}
        {flat.skipped !== null && (
          <>
            {" · "}
            <button
              type="button"
              className="hold-flat-skipped"
              aria-expanded={open}
              aria-controls={open ? list : undefined}
              onClick={() => setOpen(!open)}
            >
              {flat.skipped}
            </button>
          </>
        )}
        {" · "}
        {flat.hint.split(KEYS).map((part, i) => (i % 2 ? <kbd key={i}>{part}</kbd> : part))}
      </div>
      {flat.skipped !== null && open && (
        <ul id={list} aria-label="Dossiers sautés" className="hold-flat-errs">
          {flat.skippedFolders.map((f) => (
            <li key={f.path} title={f.path}>
              {under(flat.root, f.path)} <span>: {f.reason}</span>
            </li>
          ))}
        </ul>
      )}
      <span role="status" className="hold-unseen">
        {said}
      </span>
    </>
  );
}
