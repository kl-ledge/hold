import { expect, test } from "vitest";
import { isConnected, kindWords, liveWords, remotePlace, shownConnections } from "./remote";
import type { ConnectionsView } from "./snapshot";

test("a tab's remote path names its kind, its connection and the path on the server", () => {
  expect(remotePlace("<sftp c1>/var/www")).toEqual({ kind: "sftp", id: "c1", path: "/var/www" });
  expect(remotePlace("<s3 t2>/")).toEqual({ kind: "s3", id: "t2", path: "/" });
  expect(remotePlace("<ftp c10>/www/Noël été")).toEqual({ kind: "ftp", id: "c10", path: "/www/Noël été" });
  expect(remotePlace("D:\\Projets")).toBeNull();
  expect(remotePlace("\\\\nas\\photos")).toBeNull();
  expect(remotePlace("<résultats 3>")).toBeNull();
  expect(remotePlace("<ftps c1>/www")).toBeNull();
  expect(remotePlace("<sftp vps-prod>/var")).toBeNull();
});

const view: ConnectionsView = {
  list: [
    {
      id: "c1",
      name: "vps-prod",
      kind: "sftp",
      group: null,
      address: "deploy@vps-prod.exemple.fr",
      letter: null,
      inDrives: false,
      ftps: false,
      via: null,
    },
    { id: "c2", name: "nas", kind: "smb", group: "PERSO", address: "\\\\nas", letter: null, inDrives: false, ftps: false, via: null },
  ],
  groups: ["PERSO"],
  sessions: (["open", "slow", "lost"] as const).map((kind, n) => ({
    id: `c${n + 3}`,
    name: "x",
    state: kind === "lost" ? { kind, tries: 1 } : { kind },
    title: null,
    target: null,
    line: null,
    note: null,
    button: null,
    question: null,
    keep: null,
    oldSettings: false,
  })),
  trial: null,
  bastions: [],
  bastionsFolded: false,
  bastionTrial: null,
};

test("the drives' window lists the kinds offered, « connectée » while the session answers", () => {
  expect(shownConnections(view, ["sftp"]).map((c) => c.id)).toEqual(["c1"]);
  expect(shownConnections(view, []).length).toBe(0);
  expect([1, 3, 4, 5].map((n) => isConnected(view, `c${n}`))).toEqual([false, true, true, false]);
});

test("an open session that keeps its old settings says so in the drives' window", () => {
  const session = (oldSettings: boolean, kind: "open" | "connecting" = "open") => ({
    list: [],
    groups: [],
    trial: null,
    bastions: [],
    bastionsFolded: false,
    bastionTrial: null,
    sessions: [
      {
        id: "c1",
        name: "vps-prod",
        state: kind === "open" ? ({ kind: "open" } as const) : ({ kind: "connecting", step: "" } as const),
        title: null,
        target: null,
        line: null,
        note: null,
        button: null,
        question: null,
        keep: null,
        oldSettings,
      },
    ],
  });
  expect(liveWords(session(false), "c1")).toBe("connectée");
  expect(liveWords(session(true), "c1")).toBe("connectée · anciens réglages");
  expect(liveWords(session(true), "c2")).toBeNull();
});

test("an SMB share with a letter says it, and is a drive of LECTEURS once Windows has the letter (spec l. 82)", () => {
  const smb = (id: string, inDrives: boolean) => ({
    id,
    name: id,
    kind: "smb" as const,
    group: null,
    address: "\\\\nas\\" + id,
    letter: "Z:",
    inDrives,
    ftps: false,
    via: null,
  });
  const list = { ...view, list: [smb("photos", false), smb("films", true), view.list[0]!] };
  expect(shownConnections(list, ["smb", "sftp"]).map((c) => c.id)).toEqual(["photos", "c1"]);
  expect(kindWords(smb("photos", false))).toBe("SMB · Z:");
  expect(kindWords(view.list[0]!)).toBe("SFTP");
});

test("an FTP connection that encrypts says « FTPS », a plain one « FTP » (spec l.169)", () => {
  const ftp = (ftps: boolean) => ({
    id: "c3",
    name: "ovh-perso",
    kind: "ftp" as const,
    group: null,
    address: "ovh-perso",
    letter: null,
    inDrives: false,
    ftps,
    via: null,
  });
  expect(kindWords(ftp(true))).toBe("FTPS");
  expect(kindWords(ftp(false))).toBe("FTP");
});
