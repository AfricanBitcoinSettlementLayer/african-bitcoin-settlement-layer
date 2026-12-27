// Keys and signatures. Signing is deterministic: BIP340 with 32 zero bytes
// of auxiliary randomness, as the Rust code's `sign_schnorr_no_aux_rand`.

import { schnorr, secp256k1 } from "@noble/curves/secp256k1";
import { randomBytes } from "@noble/hashes/utils";

import { type Bytes, fail } from "absl-verify/src/bytes.ts";

const NO_AUX = new Uint8Array(32);

/** A payer's or judge's secret key: 32 bytes, kept by the wallet. */
export type SecretKey = Bytes;

/** The x-only public key of a secret key. */
export function publicKey(secret: SecretKey): Bytes {
  return schnorr.getPublicKey(secret);
}

export function signDigest(secret: SecretKey, digest: Bytes): Bytes {
  if (digest.length !== 32) fail("a digest is 32 bytes");
  return schnorr.sign(digest, secret, NO_AUX);
}

/** A new secret key from the system's random source. */
export function newSecretKey(): SecretKey {
  return secp256k1.utils.randomPrivateKey();
}

/** Fresh random bytes, for nonces, salts and one-time keys. */
export function fresh(length: number): Bytes {
  return randomBytes(length);
}
