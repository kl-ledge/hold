// « Comparer les dossiers » between a disk and S3: what is missing, what changed, then what « Par contenu » would download.
export const state = "film-comparer";

export default async function comparer({ page, shot, pointer, bridge, wait }) {
  // the window's top, then its bottom, with room for a caption under it
  const top = { x: 8, y: 44, width: 864, height: 540 };
  const low = { ...top, y: 220 };
  const line = (name) => page.locator(".hold-cmp-row", { hasText: name }).getByRole("cell");
  bridge.on("compare_set", () => void wait(250).then(() => bridge.publish("film-comparer-contenu")));

  await pointer.park(300, 390);
  await shot.start(top, "Un disque à gauche, un serveur à droite");
  await wait(900);
  await pointer.over(page.getByLabel("Dossier de droite"), 1100);
  await wait(900);

  await shot.caption("Hold montre ce qui manque et ce qui a changé", { inside: low });
  // (what is not on the server, then what is not the same there)
  await Promise.all([shot.look(low, 1100), pointer.over(line("statuts-2027.pdf").last(), 1100)]);
  await wait(600);
  await pointer.over(line("logo.svg").last(), 700);
  await wait(1300);

  await shot.caption("« Par contenu » dit combien il télécharge avant de le faire", { inside: top });
  await Promise.all([shot.look(top, 900), pointer.over(page.getByLabel("Par contenu"), 1100)]);
  await wait(700);
  await pointer.click(page.getByLabel("Par contenu"), 100);
  await page.getByText("Télécharger 2,9 Mo et comparer").waitFor();
  await wait(500);
  await pointer.to(630, 414, 900);
  await wait(3350);
}
