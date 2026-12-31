import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";

function decode(value) {
  const bytes = Buffer.from(value, "base64");
  if (!bytes.length || bytes.toString("base64") !== value) throw Error("Invalid base64");
  return bytes;
}

// Tauri wraps each complete minisign text file in base64.
function lines(value, count) {
  const text = new TextDecoder("utf-8", { fatal: true }).decode(decode(value.trim()));
  const parts = text.replace(/\r?\n$/, "").split(/\r?\n/);
  if (parts.length !== count || !parts[0].startsWith("untrusted comment: ")) {
    throw Error("Invalid minisign envelope");
  }
  return parts;
}

function check(path, publicKey, signature) {
  const key = decode(lines(publicKey, 2)[1]);
  const [, packet, comment, global] = lines(signature, 4);
  const sig = decode(packet);
  const globalSig = decode(global);
  const prefix = "trusted comment: ";
  const algorithm = sig.toString("latin1", 0, 2);
  if (key.length !== 42 || key.toString("latin1", 0, 2) !== "Ed" ||
      sig.length !== 74 || !["ED", "Ed"].includes(algorithm) ||
      !key.subarray(2, 10).equals(sig.subarray(2, 10)) ||
      !comment.startsWith(prefix) || globalSig.length !== 64) {
    throw Error("Invalid minisign packet or key ID");
  }

  const signer = createPublicKey({
    format: "jwk",
    key: { kty: "OKP", crv: "Ed25519", x: key.subarray(10).toString("base64url") },
  });
  const file = readFileSync(path);
  const message = algorithm === "ED" ? createHash("blake2b512").update(file).digest() : file;
  const raw = sig.subarray(10);
  if (!verify(null, message, signer, raw)) throw Error("Invalid installer signature");
  const signedComment = Buffer.concat([raw, Buffer.from(comment.slice(prefix.length))]);
  if (!verify(null, signedComment, signer, globalSig)) throw Error("Invalid global signature");
}

try {
  check(...process.argv.slice(2));
} catch (error) {
  console.log(error.message);
  process.exitCode = 1;
}
