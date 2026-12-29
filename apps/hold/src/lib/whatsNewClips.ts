/** The clips of « Quoi de neuf » in this Hold, by their path: their addresses only, served by the application itself. */
const CLIPS = import.meta.glob<string>("../../whats-new/*/*.{webm,webp}", { eager: true, query: "?url", import: "default" });

/**
 * The clip of a new thing.
 * @param version - The version of its notes: `0.13.0`.
 * @param id - Its name in them: `bastion`.
 * @returns The addresses of its video and of its still picture, those this Hold has.
 */
export function clipOf(version: string, id: string): { video?: string; poster?: string } {
  const video = CLIPS[`../../whats-new/${version}/${id}.webm`];
  const poster = CLIPS[`../../whats-new/${version}/${id}.webp`];
  return { ...(video !== undefined && { video }), ...(poster !== undefined && { poster }) };
}
