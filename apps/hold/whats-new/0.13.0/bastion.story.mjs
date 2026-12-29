// Paramètres › Connexions: an SFTP server that cannot be reached directly, a bastion added from its form, then « Tester ».
export const state = "film-bastion";

const NEW = { id: "b3", name: "Bastion client", address: "alice@bastion.exemple.lan" };
const line = (before) => ({ before, subject: "", after: "" });

export default async function bastion({ page, shot, pointer, bridge, wait }) {
  const form = page.locator(".hold-conn-form");
  const dialog = page.locator(".hold-bast-dialog");
  // the connections' list and the form; « Ajouter un bastion » opens in it; then down to « Tester »
  const frame = { x: 224, y: 140, width: 864, height: 540 };
  // the captions stand in the form's empty end, over its buttons
  const where = { inside: page.locator(".hold-conn-scroll") };
  const test = page.getByRole("button", { name: "Tester", exact: true });

  bridge.on("bastion_create", async () => {
    await bridge.publish(({ connections }) => ({ connections: { ...connections, bastions: [...connections.bastions, { ...NEW, usedBy: [] }] } }));
    return { id: NEW.id, refusals: [] };
  });
  const trial = (view) => bridge.publish(({ connections }) => ({ connections: { ...connections, trial: { failed: false, line: null, ...view } } }));
  bridge.on("connection_test", async () => {
    await trial({ button: "Test…", busy: true });
    void wait(1300).then(() => trial({ button: "Tester", busy: false, line: line("Connexion réussie en 0,4 s.") }));
  });

  await pointer.park(1010, 545);
  await shot.start(frame, "Ce serveur ne se joint pas directement : ouvrez « Passer par »", where);
  await wait(1900);
  await pointer.click(form.locator('[aria-haspopup="menu"]').first());
  await wait(700);

  await shot.caption("Choisissez un bastion, ou ajoutez-en un sans quitter le formulaire", where);
  await wait(1700);
  await pointer.click(page.getByText("Ajouter un bastion…"));
  await dialog.waitFor();
  await wait(300);
  await pointer.click(dialog.getByLabel("Nom"), 900);
  await page.keyboard.type(NEW.name, { delay: 55 });
  await pointer.click(dialog.getByLabel("Adresse"), 500);
  await page.keyboard.type(NEW.address, { delay: 40 });
  await wait(500);
  await pointer.click(dialog.getByRole("button", { name: "Ajouter", exact: true }));
  await dialog.waitFor({ state: "detached" });
  await wait(200);

  await shot.caption("« Tester » ouvre le bastion, puis le serveur à travers lui", where);
  await shot.look({ ...frame, y: 226 });
  await wait(900);
  await pointer.click(test, 900);
  // (its label says « Test… » meanwhile)
  await pointer.to(pointer.x, pointer.y + 26, 400);
  await page.getByText("Connexion réussie").waitFor();
  await wait(2600);
}
