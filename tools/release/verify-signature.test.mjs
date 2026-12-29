import { strict as assert } from "node:assert";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { test } from "node:test";
import { checkSignature } from "./verify-signature.mjs";

const FILE = Buffer.from("an installer");
const ID = Buffer.from("12345678");

function keys() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const raw = publicKey.export({ format: "der", type: "spki" }).subarray(-32);
  const text = `untrusted comment: key\n${Buffer.concat([Buffer.from("Ed"), ID, raw]).toString("base64")}\n`;
  return { privateKey, pubkey: Buffer.from(text).toString("base64") };
}

/** A .sig as Tauri writes it. */
function signature(privateKey, comment, id = ID) {
  const s = sign(null, createHash("blake2b512").update(FILE).digest(), privateKey);
  const global = sign(null, Buffer.concat([s, Buffer.from(comment)]), privateKey).toString("base64");
  const signed = Buffer.concat([Buffer.from("ED"), id, s]).toString("base64");
  return Buffer.from(`untrusted comment: s\n${signed}\ntrusted comment: ${comment}\n${global}\n`).toString("base64");
}
const COMMENT = "timestamp:1\tfile:Hold_1.2.3_x64-setup.exe\tversion:1.2.3";

test("the updater's signature for this file and version passes", () => {
  const k = keys();
  checkSignature({ file: FILE, signature: signature(k.privateKey, COMMENT), pubkey: k.pubkey, version: "1.2.3" });
});

test("another file, version or key is refused", () => {
  const k = keys();
  const good = { file: FILE, signature: signature(k.privateKey, COMMENT), pubkey: k.pubkey, version: "1.2.3" };
  assert.throws(() => checkSignature({ ...good, file: Buffer.from("another") }), /not this file's/);
  assert.throws(() => checkSignature({ ...good, version: "1.2.4" }), /does not name version 1\.2\.4/);
  assert.throws(() => checkSignature({ ...good, pubkey: keys().pubkey }), /not this file's/);
  assert.throws(() => checkSignature({ ...good, signature: signature(k.privateKey, COMMENT, Buffer.from("87654321")) }), /another key/);
  assert.throws(() => checkSignature({ ...good, signature: "" }), /not minisign's/);
});

test("a trusted comment changed after the signature is refused", () => {
  const k = keys();
  const text = Buffer.from(signature(k.privateKey, COMMENT), "base64").toString().replace("version:1.2.3", "version:9.9.9");
  assert.throws(
    () => checkSignature({ file: FILE, signature: Buffer.from(text).toString("base64"), pubkey: k.pubkey, version: "9.9.9" }),
    /trusted comment was changed/,
  );
});
