import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { readFileSync } from "node:fs";

const { publicKey, privateKey } = generateKeyPairSync("ed25519");
const id = randomBytes(8);
const file = readFileSync(process.argv[2]);
const digest = createHash("blake2b512").update(file).digest();
const comment = "timestamp:123456\tfile:App-setup.exe";
const encode = (...parts) => Buffer.concat(parts).toString("base64");
const wrap = text => Buffer.from("untrusted comment: test\n" + text + "\n").toString("base64");
function key(pub) {
  const raw = Buffer.from(pub.export({ format: "jwk" }).x, "base64url");
  return wrap(encode(Buffer.from("Ed"), id, raw));
}
function signature(mode, damage) {
  const raw = sign(null, mode === "ED" ? digest : file, privateKey);
  const global = sign(null, Buffer.concat([raw, Buffer.from(comment)]), privateKey);
  if (damage === "signature") raw[0] ^= 1;
  if (damage === "global") global[0] ^= 1;
  const packet = encode(Buffer.from(mode), id, raw);
  return wrap([packet, "trusted comment: " + comment + (damage === "comment" ? "!" : ""), encode(global)].join("\n"));
}

console.log(JSON.stringify({
  key: key(publicKey),
  wrongKey: key(generateKeyPairSync("ed25519").publicKey), // same ID
  good: signature("ED"),
  legacy: signature("Ed"),
  badSignature: signature("ED", "signature"),
  badGlobal: signature("ED", "global"),
  badComment: signature("ED", "comment"),
}));
