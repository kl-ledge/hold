// Paramètres: from one family of sections to the next, their settings in cards.
export const state = "film-parametres";

export default async function parametres({ page, shot, pointer, wait }) {
  const section = (name) => page.locator(".hold-set-nav-item", { hasText: name });
  // the window whole; the captions stand in its title bar, empty there
  const where = { inside: { x: 0, y: 0, width: 864, height: 55 } };

  await pointer.park(420, 300);
  await shot.start({ x: 0, y: 0, width: 864, height: 540 }, "Les sections sont rangées par familles", where);
  await wait(1100);
  await pointer.click(section("Affichage"), 700);
  await wait(1300);
  await shot.caption("Dans chacune, les réglages sont en cartes", where);
  await pointer.click(section("Copies"), 600);
  await wait(1500);
  await pointer.to(130, 440, 400);
  for (let i = 0; i < 10; i++) {
    await page.mouse.wheel(0, 24);
    await wait(25);
  }
  await pointer.click(section("Ligne de commande"), 500);
  await wait(1700);
}
