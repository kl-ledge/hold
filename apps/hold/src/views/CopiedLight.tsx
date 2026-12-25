/**
 * The green light over what was just copied as text, fading once. Its
 * `key` is the copy's number: another copy is another light, that starts again.
 * @returns The light.
 */
export function CopiedLight() {
  return <span aria-hidden="true" className="hold-copied" />;
}
