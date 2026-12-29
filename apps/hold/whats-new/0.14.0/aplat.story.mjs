// Ctrl B on a folder of invoices: its files and those of its subfolders in one list, then three of them copied, their
// subfolders kept.
export const state = "film-aplat-dossier";

export default async function aplat({ page, shot, pointer, bridge, wait }) {
  // the left pane whole and the beginning of the other one; the captions stand on the command line, under the panes
  const frame = { x: 0, y: 44, width: 864, height: 540 };
  const step = (name) => bridge.publish(`film-aplat-${name}`);
  const dialog = page.getByRole("dialog", { name: "Copier 3 fichiers" });
  const files = page.locator('.hold-pane[data-pane="0"] .hold-row');

  bridge.on("act", async ({ action }) => {
    if (action === "flatView") {
      await step("lecture");
      void wait(1100).then(() => step("liste"));
    }
    if (action === "copyToOther") await step("copier");
  });
  let marked = 0;
  bridge.on("mark_row", () => step(`marque-${++marked}`));
  bridge.on("dialog_submit", () => void wait(200).then(() => step("copie")));

  await pointer.park(470, 400);
  await shot.start(frame, "Des factures, rangées par année et par sujet");
  await wait(1700);

  await shot.caption("Ctrl B : tous les fichiers, sous-dossiers compris");
  await wait(700);
  await page.keyboard.press("Control+KeyB");
  await page.getByRole("note").getByText("19 fichiers dans 10 dossiers").waitFor();
  await wait(1100);
  shot.still();
  await pointer.to(250, 400, 700);
  await wait(500);

  await shot.caption("Marquez des fichiers, puis F5 pour les copier");
  for (let i = 0; i < 12; i++) {
    await page.mouse.wheel(0, 24);
    await wait(28);
  }
  await wait(300);
  await page.keyboard.down("Control");
  for (const [name, nth] of [
    ["contrat-energie", 0],
    ["contrat-energie", 1],
    ["lave-linge", 0],
  ]) {
    const row = files.filter({ hasText: name }).nth(nth);
    const at = await row.boundingBox();
    await pointer.click({ boundingBox: () => ({ ...at, width: 220 }) }, 480);
    await wait(150);
  }
  await page.keyboard.up("Control");
  await wait(500);
  await page.keyboard.press("F5");
  await dialog.waitFor();
  await wait(500);

  await shot.caption("« Garder les sous-dossiers » les recrée à l’arrivée");
  await pointer.click(dialog.getByRole("checkbox"), 800);
  // (beside the box: it hides no tick)
  await pointer.to(pointer.x - 14, pointer.y + 34, 350);
  await wait(1700);
  await pointer.click(dialog.getByRole("button", { name: "Copier", exact: true }), 800);
  await dialog.waitFor({ state: "detached" });
  await page.locator('.hold-pane[data-pane="1"] .hold-row', { hasText: "2025" }).waitFor();
  await shot.look({ ...frame, x: 296 }, 900);
  await pointer.to(700, 205, 700);
  await wait(1500);
}
