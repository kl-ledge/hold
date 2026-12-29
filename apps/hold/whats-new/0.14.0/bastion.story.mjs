// A connection's page: an address typed in « Bastion » makes the bastion, then « Tester ».
export const state = "film-bastion";

const ADDRESS = "alice@192.0.2.8";
// (as Rust makes it: its host for a name, the SSH agent)
const MADE = { id: "b3", name: "192.0.2.8", address: ADDRESS, auth: "agent", usedBy: [] };

export default async function bastion({ page, shot, pointer, bridge, wait }) {
  // the page, without the sections' bar; then down to « Tester »
  const top = { x: 252, y: 44, width: 864, height: 540 };
  const low = { ...top, y: 260 };
  // the captions stand beside « ‹ Connexions », then between the form and the bottom line: nothing is under them
  const above = { inside: { ...top, height: 66 } };
  const below = { inside: { ...top, height: 682 } };
  const field = page.getByRole("combobox", { name: "Bastion" });
  const change = (next) => bridge.publish(({ connections }) => ({ connections: { ...connections, ...next(connections) } }));

  bridge.on("bastion_create_from", async () => {
    await change(({ bastions }) => ({ bastions: [...bastions, MADE] }));
    return { id: MADE.id, line: null, refusals: [], gone: false };
  });
  const trial = (view) => change(() => ({ trial: { failed: false, line: null, ...view } }));
  bridge.on("connection_test", async () => {
    await trial({ button: "Test…", busy: true });
    const line = { before: "Connexion réussie en 0,4 s.", subject: "", after: "" };
    void wait(1200).then(() => trial({ button: "Tester", busy: false, line }));
  });

  await page.locator('[data-id="c1"]').click();
  await field.waitFor();
  await wait(300);
  await pointer.park(760, 560);
  await shot.start(top, "Un serveur derrière un bastion ? Un seul champ à remplir", above);
  await wait(1500);
  await pointer.click(field, 800);
  await shot.caption("Choisissez un bastion connu, ou tapez une adresse", above);
  await wait(2000);
  await page.keyboard.type(ADDRESS, { delay: 65 });
  await wait(700);
  await shot.caption("Entrée : Hold crée le bastion", above);
  await wait(600);
  await page.keyboard.press("Enter");
  await page.getByText("Hold passe par").waitFor();
  shot.still();
  await wait(2000);

  await shot.caption("« Tester » passe par le bastion, puis ouvre le serveur", below);
  await wait(60);
  await shot.look(low);
  await pointer.click(page.getByRole("button", { name: "Tester", exact: true }), 800);
  // (its label says « Test… » meanwhile)
  await pointer.to(pointer.x + 60, pointer.y - 24, 400);
  await page.getByText("Connexion réussie").waitFor();
  await wait(2000);
}
