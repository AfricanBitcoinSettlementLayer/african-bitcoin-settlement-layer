// Bytes, hashes and BIP340 signatures: the only primitives ABSL records use.

import { schnorr } from "@noble/curves/secp256k1";
import { sha256 as nobleSha256 } from "@noble/hashes/sha256";

export type Bytes = Uint8Array;

export class RecordError extends Error {}

export function fail(reason: string): never {
  throw new RecordError(reason);
}

export function hex(bytes: Bytes): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export function unhex(text: string): Bytes {
  if (text.length % 2 !== 0 || !/^[0-9a-f]*$/i.test(text)) fail("not hex");
  const out = new Uint8Array(text.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(text.slice(2 * i, 2 * i + 2), 16);
  return out;
}

export function ascii(text: string): Bytes {
  return new TextEncoder().encode(text);
}

export function concat(...parts: Bytes[]): Bytes {
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

export function equal(a: Bytes, b: Bytes): boolean {
  return a.length === b.length && a.every((byte, i) => byte === b[i]);
}

/** Byte-wise order, as Rust sorts `[u8; 32]`. */
export function compare(a: Bytes, b: Bytes): number {
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    if (a[i] !== b[i]) return a[i]! - b[i]!;
  }
  return a.length - b.length;
}

export function isZero(bytes: Bytes): boolean {
  return bytes.every((byte) => byte === 0);
}

export function sha256(...parts: Bytes[]): Bytes {
  return nobleSha256(concat(...parts));
}

/** A domain string as Rust writes it, with its closing NUL byte. */
export function domain(text: string): Bytes {
  return concat(ascii(text), new Uint8Array([0]));
}

/** A 16-byte record tag: the name padded with zero bytes. */
export function tag(text: string): Bytes {
  const out = new Uint8Array(16);
  out.set(ascii(text).slice(0, 16));
  return out;
}

export function u8(value: number): Bytes {
  return new Uint8Array([value]);
}

export function u32(value: number): Bytes {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setUint32(0, value);
  return out;
}

export function u64(value: bigint): Bytes {
  const out = new Uint8Array(8);
  new DataView(out.buffer).setBigUint64(0, value);
  return out;
}

/** Reads a fixed-layout record field by field, and refuses short input. */
export class Reader {
  private at = 0;
  private readonly bytes: Bytes;
  constructor(bytes: Bytes) {
    this.bytes = bytes;
  }

  take(length: number): Bytes {
    if (this.at + length > this.bytes.length) fail("record too short");
    const out = this.bytes.slice(this.at, this.at + length);
    this.at += length;
    return out;
  }

  key(): Bytes {
    return this.take(32);
  }

  byte(): number {
    return this.take(1)[0]!;
  }

  u32(): number {
    return new DataView(this.take(4).buffer).getUint32(0);
  }

  u64(): bigint {
    return new DataView(this.take(8).buffer).getBigUint64(0);
  }

  expectTag(name: string): void {
    if (!equal(this.take(16), tag(name))) fail(`not an ${name} record`);
  }

  get offset(): number {
    return this.at;
  }

  end(): void {
    if (this.at !== this.bytes.length) fail("record has trailing bytes");
  }
}

/** BIP340 verification of a signature over a 32-byte digest. */
export function verifySchnorr(key: Bytes, digest: Bytes, signature: Bytes): boolean {
  if (key.length !== 32 || digest.length !== 32 || signature.length !== 64) return false;
  try {
    return schnorr.verify(signature, digest, key);
  } catch {
    return false;
  }
}

export function requireSignature(key: Bytes, digest: Bytes, signature: Bytes, what: string): void {
  if (!verifySchnorr(key, digest, signature)) fail(`${what}: the signature does not verify`);
}

/** A valid BIP340 x-only public key. */
export function isXOnlyKey(key: Bytes): boolean {
  if (key.length !== 32) return false;
  try {
    schnorr.utils.lift_x(BigInt("0x" + hex(key)));
    return true;
  } catch {
    return false;
  }
}
