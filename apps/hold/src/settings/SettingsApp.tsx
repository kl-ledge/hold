import { useRootAccent } from "../lib/accent";
import { intents } from "../lib/ipc";
import { useRootTheme } from "../lib/theme";
import { useSnapshot } from "../lib/useSnapshot";
import { SettingsWindow } from "./SettingsWindow";

/**
 * The page of the Settings window (`index.html?window=settings`): the same snapshot as the files window, in the same
 * theme. (Taille de l'interface is the webview's zoom, which Rust sets on each window.)
 * @returns The window, once the first snapshot is there.
 */
export function SettingsApp() {
  const snapshot = useSnapshot();
  useRootTheme(snapshot?.theme.theme);
  useRootAccent(snapshot?.theme.accent);
  if (!snapshot) return null;
  // (a folder inside an archive cannot be a favourite: « Ajouter le dossier du volet » is greyed there)
  const tab = snapshot.panes[snapshot.activePane]?.tab;
  const pane = tab && tab.archive === null ? tab.path : null;
  // « Ouvrir dans le volet » opens in the files window's active tab
  const openIn = tab
    ? (id: string) => void intents.connectionOpen(tab.id, id).catch((error: unknown) => console.error("connection_open failed", error))
    : null;
  return (
    <SettingsWindow
      settings={snapshot.settings}
      theme={snapshot.theme}
      keymap={snapshot.keymap}
      pane={pane}
      update={snapshot.update}
      latest={snapshot.whatsNew.latest}
      connections={snapshot.connections}
      offered={snapshot.offeredKinds}
      openIn={openIn}
      keptOld={snapshot.keptOld ?? []}
      unsent={snapshot.unsent ?? []}
      question={snapshot.ops.question}
    />
  );
}
