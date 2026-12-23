import { memo, useMemo } from "react";
import { selectedText, splitText } from "../lib/textBlocks";

/**
 * The text of a file, in Geist Mono with its lines wrapped, as text and never as HTML. It can
 * be selected and copied. It is drawn by blocks, see `splitText`; drawn again only when it changes.
 * @param props - `text`, the file's, or its beginning; `note`, the snapshot's sentence that says so.
 * @returns The text and its note.
 */
export const PreviewText = memo(function PreviewText({ text, note }: { text: string; note: string | null }) {
  const blocks = useMemo(() => splitText(text), [text]);
  if (blocks.length === 0) return <div className="hold-view-words">(fichier vide)</div>;
  return (
    <>
      <div
        className="hold-view-text"
        onCopy={(event) => {
          event.preventDefault();
          event.clipboardData.setData("text/plain", selectedText(event.currentTarget, document.getSelection()));
        }}
      >
        {blocks.map((block, i) => (
          <div key={i} style={{ containIntrinsicBlockSize: `auto ${block.lines * 19}px` }}>
            {block.text}
          </div>
        ))}
      </div>
      {note !== null && <div className="hold-view-note">{note}</div>}
    </>
  );
});
