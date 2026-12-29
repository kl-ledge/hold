// Paramètres › Connexions: a new folder and its subfolder, a connection dragged into it, then its page.
export const state = "film-connexions";

export default async function connexions({ page, shot, pointer, bridge, wait }) {
  // the list, without the sections' bar
  const frame = { x: 252, y: 44, width: 864, height: 540 };
  const row = page.locator('[data-id="c20"]');
  const change = (next) => bridge.publish(({ connections }) => ({ connections: { ...connections, ...next(connections) } }));
  /** Puts the folder `path` after those of its parent, as Rust does. */
  const added = (groups, path) => {
    const parent = path.slice(0, path.lastIndexOf("/") + 1);
    const at = parent ? groups.findLastIndex((g) => `${g}/`.startsWith(parent)) + 1 : groups.length;
    return groups.toSpliced(at, 0, path);
  };

  bridge.on("connection_folder_create", async ({ parent }) => {
    const path = parent ? `${parent}/Nouveau dossier` : "Nouveau dossier";
    await change(({ groups }) => ({ groups: added(groups, path) }));
    return path;
  });
  bridge.on("connection_folder_rename", async ({ path, name }) => {
    const to = path.slice(0, path.lastIndexOf("/") + 1) + name;
    await change(({ groups }) => ({ groups: groups.map((g) => (g === path ? to : g)) }));
    return to;
  });
  // (those without a folder first, then each folder's)
  bridge.on("connection_place", ({ id, group }) =>
    change(({ list, groups }) => {
      const moved = list.map((c) => (c.id === id ? { ...c, group } : c));
      return { list: [null, ...groups].flatMap((g) => moved.filter((c) => c.group === g)) };
    }),
  );
  const type = async (name) => {
    await page.getByLabel("Nom du dossier").waitFor();
    await wait(300);
    await page.keyboard.type(name, { delay: 60 });
    await wait(300);
    await page.keyboard.press("Enter");
  };

  await pointer.park(700, 120);
  await shot.start(frame, "Vos connexions se rangent maintenant en dossiers");
  await wait(1500);
  await pointer.click(page.getByRole("button", { name: "Nouveau dossier" }), 700);
  await type("Clients");
  await wait(500);

  await shot.caption("Un dossier peut en contenir d’autres");
  await pointer.click(page.getByRole("button", { name: "Sous-dossier dans Clients" }), 1000);
  await type("Recette");
  await wait(500);

  await shot.caption("Glissez-y une connexion");
  const from = await row.boundingBox();
  await pointer.to(from.x + 190, from.y + from.height / 2, 900);
  await wait(200);
  await page.mouse.down();
  await wait(150);
  const into = await page.getByText("Dossier vide. Glissez-y une connexion.").boundingBox();
  await pointer.to(into.x + 170, into.y + into.height / 2, 1300);
  await wait(450);
  await page.mouse.up();
  await page.locator('[data-into="Clients/Recette"] [data-id="c20"]').waitFor();
  await wait(700);
  shot.still();
  await wait(600);

  // (at the top, between the title and the buttons: the page fills the bottom)
  await shot.caption("Un clic ouvre sa page", { inside: { ...frame, width: 780, height: 66 } });
  await wait(500);
  await pointer.click(row, 500);
  await page.getByRole("heading", { name: "srv-recette" }).waitFor();
  await wait(2400);
}
