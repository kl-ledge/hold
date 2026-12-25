/** The agent whose question a window asks. */
export interface Asker {
  name: string;
  /** What it does, after its name: `copie 12 fichiers vers E:\\Sauvegarde`. */
  does: string;
}

/**
 * The first line of an agent's question (mockup `docs/mockups/agents`): « claude-code copie 12 fichiers vers
 * `E:\Sauvegarde` et attend votre réponse. »; nothing in the person's own.
 * @param props - `agent`, whose question it is, or `null`.
 * @returns The line.
 */
export function AskerLine({ agent }: { agent: Asker | null }) {
  if (!agent) return null;
  return (
    <div className="hold-modal-text">
      <b className="hold-agents-asker">{agent.name}</b> {agent.does && `${agent.does} et `}attend votre réponse.
    </div>
  );
}
