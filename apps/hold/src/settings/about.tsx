import { version } from "../../package.json";
import { filesFocus, intents } from "../lib/ipc";
import type { UpdateView, WhatsNewNotes } from "../lib/snapshot";
import { Logo } from "../views/Logo";
import type { Row, Section } from "./sections";

/** What the « Mises à jour » line shows in one state of the update. */
export interface UpdateLine {
  /** The button's text. */
  button: string;
  /** What a click does; `null`, greyed. */
  act: "check" | "install" | null;
  /** The words beside the button; empty before the first check. */
  say: string;
  tone?: "ok" | "error";
  /** The grey sentence under the button. */
  hint: string;
}

const ALONE = "Hold cherche aussi de lui-même, toutes les six heures.";
const RESTARTS = "Hold se ferme, s’installe et se rouvre.";

/**
 * The « Mises à jour » line for each state of the update (mockup `docs/mockups/a-propos/index.html`).
 * @param update - Where Hold's own update stands.
 * @returns Its button and texts.
 */
export function updateLine(update: UpdateView): UpdateLine {
  switch (update.state) {
    case "idle":
      return { button: "Rechercher", act: "check", say: "", hint: ALONE };
    case "checking":
      return { button: "Rechercher", act: null, say: "Recherche en cours…", hint: ALONE };
    case "upToDate":
      return { button: "Rechercher", act: "check", say: "Hold est à jour.", tone: "ok", hint: ALONE };
    case "downloading":
      return {
        button: "Rechercher",
        act: null,
        say: `Téléchargement de Hold ${update.version}…`,
        hint: "Vous pourrez l’installer dès qu’il sera téléchargé.",
      };
    case "ready":
      return {
        button: `Installer ${update.version}`,
        act: "install",
        say: `Hold ${update.version} est prêt.`,
        hint: `${RESTARTS} Si des copies sont en cours, il vous demande d’abord.`,
      };
    case "installing":
      return { button: `Installer ${update.version}`, act: null, say: `Installation de Hold ${update.version}…`, hint: RESTARTS };
    case "failed":
      return {
        button: "Réessayer",
        act: "check",
        say: "La mise à jour n’a pas abouti.",
        tone: "error",
        hint: "Vérifiez votre connexion. Hold réessaiera aussi de lui-même.",
      };
  }
}

/** Looks for an update now; the snapshot shows what it finds. */
function check(): void {
  intents.checkForUpdate().catch((error: unknown) => console.error("check_for_update failed", error));
}

/**
 * Installs the update that is ready. The files window comes to the front: « Des copies sont en cours » asks there, and
 * an install put off is said there.
 */
function install(): void {
  intents
    .installUpdate()
    .then(() => filesFocus())
    .catch((error: unknown) => console.error("install_update failed", error));
}

/**
 * The button and the words beside it. Greyed, the button keeps the keyboard's focus (`aria-disabled`): it is the same
 * one from « Rechercher » to « Installer ».
 * @param props - `line`, what to show.
 * @returns The controls.
 */
function UpdateControls({ line }: { line: UpdateLine }) {
  const { act } = line;
  return (
    <>
      <button
        type="button"
        className="hold-set-button"
        data-primary={act === "install" || undefined}
        aria-disabled={act === null || undefined}
        onClick={act === "check" ? check : act === "install" ? install : undefined}
      >
        {line.button}
      </button>
      <span className="hold-set-update" data-tone={line.tone} role="status">
        {line.tone === "ok" && (
          <svg aria-hidden="true" className="hold-set-foot-ok" width="14" height="14" viewBox="0 0 24 24">
            <path d="M5 12.5l4.5 4.5L19 7.5" />
          </svg>
        )}
        {line.say}
      </span>
    </>
  );
}

/**
 * The « Quoi de neuf » line: the latest notes' version and titles, and « Revoir », which opens their page again.
 * @param latest - The notes.
 * @param open - Opens the page.
 * @returns The line.
 */
function newsRow(latest: WhatsNewNotes, open: () => void): Row {
  return {
    id: "news",
    label: "Quoi de neuf",
    words: "nouveautés version vidéo",
    live: true,
    hint: latest.features.map((f) => f.title).join(" · "),
    controls: (
      <>
        <button type="button" className="hold-set-button" onClick={open}>
          Revoir
        </button>
        <span className="hold-set-note">Hold {latest.version}</span>
      </>
    ),
  };
}

/** « À propos »: Hold's version and its updates. No setting: nothing to put back, and the bottom line stays empty. */
export const about: Section = {
  id: "about",
  name: "À propos",
  family: "Hold",
  lead: "La version de Hold et ses mises à jour.",
  reset: false,
  rest: "",
  blocks: ({ update, news }) => {
    const line = updateLine(update);
    return [
      {
        name: "Version",
        rows: [
          {
            id: "version",
            label: "Version installée",
            live: true,
            controls: (
              <span className="hold-set-version">
                <Logo size={20} />
                <span>Hold {version}</span>
              </span>
            ),
          },
          {
            id: "update",
            label: "Mises à jour",
            words: "rechercher une mise à jour",
            live: true,
            hint: line.hint,
            controls: <UpdateControls line={line} />,
          },
          ...(news.latest ? [newsRow(news.latest, news.open)] : []),
        ],
      },
    ];
  },
};
