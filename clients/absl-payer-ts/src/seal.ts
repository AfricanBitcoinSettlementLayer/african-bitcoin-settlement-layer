// Sealed statements: a party's statement, readable only by the judges of
// its round. ChaCha20-Poly1305 under a fresh content key; the content key
// wrapped for each judge under SHA-256 of an ECDH secret between a one-time
// key and the judge's x-only key taken with even y, as BIP340 does.

import { chacha20poly1305 } from "@noble/ciphers/chacha";
import { secp256k1 } from "@noble/curves/secp256k1";

import { type Bytes, compare, concat, domain, equal, fail, sha256, tag, u8 } from "absl-verify/src/bytes.ts";

import { type SecretKey, fresh, publicKey } from "./sign.ts";

const MAX_RECIPIENTS = 9;
const MAX_STATEMENT = 512 * 1024;
const ZERO_NONCE = new Uint8Array(12);

/** What a seal is bound to, so it cannot be moved to another order, round
 * or side. `party` is 1 for the provider, 2 for the payer. */
export function sealContext(poolId: Bytes, orderId: Bytes, round: number, party: number): Bytes {
  return sha256(domain("ABSL/EVIDENCE/1/aad"), poolId, orderId, new Uint8Array([round, party]));
}

function evenPoint(xOnly: Bytes): Bytes {
  return concat(u8(2), xOnly);
}

function wrapKey(shared: Bytes, ephemeral: Bytes, recipient: Bytes): Bytes {
  return sha256(domain("ABSL/EVIDENCE/1/wrap"), shared, ephemeral, recipient);
}

function ecdh(secret: SecretKey, point: Bytes): Bytes {
  // libsecp256k1's default: SHA-256 of the compressed shared point.
  return sha256(secp256k1.getSharedSecret(secret, point, true));
}

export interface SealRandomness {
  oneTimeKey: SecretKey;
  contentKey: Bytes;
  nonce: Bytes;
}

/** Seal a statement to the judges of its round. Leave `randomness` out:
 * it is fresh each time, and only tests give it. */
export function sealStatement(statement: Bytes, judges: Bytes[], context: Bytes, randomness?: SealRandomness): Bytes {
  const sorted = [...judges].sort(compare);
  if (
    judges.length === 0 ||
    judges.length > MAX_RECIPIENTS ||
    sorted.some((key, i) => i > 0 && equal(key, sorted[i - 1]!)) ||
    statement.length === 0 ||
    statement.length > MAX_STATEMENT
  ) {
    fail("a seal names 1 to 9 different judges and holds 1 byte to 512 KiB");
  }
  const { oneTimeKey, contentKey, nonce } = randomness ?? {
    oneTimeKey: secp256k1.utils.randomPrivateKey(),
    contentKey: fresh(32),
    nonce: fresh(12),
  };
  const ephemeral = secp256k1.getPublicKey(oneTimeKey, true);
  const parts: Bytes[] = [tag("ABSL-SEALED/1"), ephemeral, u8(sorted.length)];
  for (const judge of sorted) {
    const wrapper = chacha20poly1305(wrapKey(ecdh(oneTimeKey, evenPoint(judge)), ephemeral, judge), ZERO_NONCE);
    parts.push(judge, wrapper.encrypt(contentKey));
  }
  parts.push(nonce);
  const header = concat(...parts);
  const body = chacha20poly1305(contentKey, nonce, concat(context, header)).encrypt(statement);
  return concat(header, body);
}

/** The judges a seal names. Anyone can read these. */
export function sealRecipients(sealed: Bytes): Bytes[] {
  return parseSeal(sealed).recipients.map((item) => item.key);
}

function parseSeal(sealed: Bytes) {
  if (sealed.length < 50 || !equal(sealed.slice(0, 16), tag("ABSL-SEALED/1"))) fail("not a sealed statement");
  const ephemeral = sealed.slice(16, 49);
  const count = sealed[49]!;
  if (count === 0 || count > MAX_RECIPIENTS) fail("a seal names 1 to 9 judges");
  const recipients: { key: Bytes; wrapped: Bytes }[] = [];
  let at = 50;
  for (let i = 0; i < count; i++) {
    if (sealed.length < at + 80) fail("a seal is cut short");
    const key = sealed.slice(at, at + 32);
    if (recipients.length && compare(recipients.at(-1)!.key, key) >= 0) fail("a seal's judges are not in key order");
    recipients.push({ key, wrapped: sealed.slice(at + 32, at + 80) });
    at += 80;
  }
  const nonce = sealed.slice(at, at + 12);
  at += 12;
  if (sealed.length < at + 17 || sealed.length - at - 16 > MAX_STATEMENT) fail("a seal is cut short");
  return { ephemeral, recipients, nonce, bodyStart: at };
}

/** Open a statement sealed to this judge. */
export function openStatement(sealed: Bytes, context: Bytes, judge: SecretKey): Bytes {
  const header = parseSeal(sealed);
  const me = publicKey(judge);
  const mine = header.recipients.find((item) => equal(item.key, me)) ?? fail("this statement is not sealed to this judge");
  // The sender used the even-y point; ECDH with either secret of that x
  // gives a point with the same x, and the compressed form hashed here
  // must match, so use the secret whose point has even y.
  const full = secp256k1.getPublicKey(judge, true);
  const secret = full[0] === 2 ? judge : negate(judge);
  const contentKey = chacha20poly1305(wrapKey(ecdh(secret, header.ephemeral), header.ephemeral, me), ZERO_NONCE).decrypt(mine.wrapped);
  return chacha20poly1305(contentKey, header.nonce, concat(context, sealed.slice(0, header.bodyStart))).decrypt(sealed.slice(header.bodyStart));
}

function negate(secret: SecretKey): SecretKey {
  const n = secp256k1.CURVE.n;
  let value = 0n;
  for (const byte of secret) value = (value << 8n) | BigInt(byte);
  let out = (n - value) % n;
  const bytes = new Uint8Array(32);
  for (let i = 31; i >= 0; i--) {
    bytes[i] = Number(out & 0xffn);
    out >>= 8n;
  }
  return bytes;
}
