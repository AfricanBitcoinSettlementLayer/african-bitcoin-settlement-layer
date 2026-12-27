// A BOLT11 invoice, read and checked: checksum, signature, amount in whole
// satoshi, payment hash and the node that signed it.

import { secp256k1 } from "@noble/curves/secp256k1";

import { type Bytes, ascii, concat, equal, fail, sha256 } from "absl-verify/src/bytes.ts";

const CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";
const GENERATOR = [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3];
const NETWORKS: Record<string, string> = { bc: "mainnet", tb: "testnet", tbs: "signet", bcrt: "regtest" };

export interface Invoice {
  network: string;
  amountSats: bigint;
  paymentHash: Bytes;
  createdAt: bigint;
  expiresAt: bigint;
  /** The compressed key of the node that signed the invoice. */
  payeeNodeId: Bytes;
}

function polymod(values: number[]): number {
  let check = 1;
  for (const value of values) {
    const top = check >>> 25;
    check = ((check & 0x1ffffff) << 5) ^ value;
    for (let i = 0; i < 5; i++) if ((top >>> i) & 1) check ^= GENERATOR[i]!;
  }
  return check >>> 0;
}

function expand(prefix: string): number[] {
  const codes = [...prefix].map((c) => c.charCodeAt(0));
  return [...codes.map((c) => c >> 5), 0, ...codes.map((c) => c & 31)];
}

function wordsToBytes(words: number[], pad: boolean): Bytes {
  let accumulator = 0;
  let bits = 0;
  const out: number[] = [];
  for (const word of words) {
    accumulator = (accumulator << 5) | word;
    bits += 5;
    while (bits >= 8) {
      bits -= 8;
      out.push((accumulator >> bits) & 0xff);
    }
  }
  if (pad && bits > 0) out.push((accumulator << (8 - bits)) & 0xff);
  else if (!pad && bits >= 5) fail("an invoice field has stray bits");
  return new Uint8Array(out);
}

function wordsToNumber(words: number[]): bigint {
  return words.reduce((n, w) => (n << 5n) | BigInt(w), 0n);
}

function amountOf(prefix: string): { network: string; millisats: bigint } {
  const found = /^ln(bcrt|tbs|tb|bc)(\d*)([munp]?)$/.exec(prefix) ?? fail("not a Bitcoin Lightning invoice");
  const [, net, digits, unit] = found;
  if (!digits || digits.startsWith("0")) fail("an ABSL invoice states its amount");
  const value = BigInt(digits);
  const btc = 100_000_000_000n;
  const millisats = { "": value * btc, m: (value * btc) / 1_000n, u: (value * btc) / 1_000_000n, n: (value * btc) / 1_000_000_000n }[unit!] ??
    (value % 10n === 0n ? value / 10n : fail("an amount below a millisatoshi"));
  return { network: NETWORKS[net!]!, millisats };
}

export function decodeInvoice(text: string): Invoice {
  if (/[A-Z]/.test(text) && /[a-z]/.test(text)) fail("an invoice in mixed case");
  const invoice = text.toLowerCase();
  const split = invoice.lastIndexOf("1");
  const prefix = invoice.slice(0, split);
  const words = [...invoice.slice(split + 1)].map((c) => {
    const at = CHARSET.indexOf(c);
    return at >= 0 ? at : fail("an invoice with a character outside bech32");
  });
  if (words.length < 6 + 7 + 104 || polymod([...expand(prefix), ...words]) !== 1) fail("the invoice's checksum is wrong");
  const { network, millisats } = amountOf(prefix);
  if (millisats === 0n || millisats % 1_000n !== 0n) fail("an ABSL invoice is for whole satoshi");

  const data = words.slice(0, -6);
  const signed = data.slice(0, -104);
  const signature = wordsToBytes(data.slice(-104), false);
  const createdAt = wordsToNumber(signed.slice(0, 7));
  let paymentHash: Bytes | undefined;
  let namedPayee: Bytes | undefined;
  let expiry = 3600n;
  let fields = signed.slice(7);
  while (fields.length) {
    if (fields.length < 3) fail("an invoice field is cut short");
    const [type, high, low] = fields as [number, number, number];
    const length = high * 32 + low;
    const value = fields.slice(3, 3 + length);
    if (value.length !== length) fail("an invoice field is cut short");
    fields = fields.slice(3 + length);
    if (type === 1 && length === 52 && !paymentHash) paymentHash = wordsToBytes(value, false);
    else if (type === 19 && length === 53 && !namedPayee) namedPayee = wordsToBytes(value, false);
    else if (type === 6) expiry = wordsToNumber(value);
  }
  if (!paymentHash) fail("the invoice has no payment hash");
  const digest = sha256(concat(ascii(prefix), wordsToBytes(signed, true)));
  const recovery = signature[64]!;
  if (recovery > 3) fail("the invoice's signature is not recoverable");
  const recoverable = secp256k1.Signature.fromCompact(signature.slice(0, 64)).addRecoveryBit(recovery);
  const payee = recoverable.recoverPublicKey(digest);
  if (!secp256k1.verify(recoverable.toCompactRawBytes(), digest, payee.toRawBytes(true), { prehash: false, lowS: false })) fail("the invoice's signature is wrong");
  const payeeNodeId = payee.toRawBytes(true);
  if (namedPayee && !equal(namedPayee, payeeNodeId)) fail("the invoice names another node than the one that signed it");
  return { network, amountSats: millisats / 1_000n, paymentHash, createdAt, expiresAt: createdAt + expiry, payeeNodeId };
}

/** True when the preimage is the secret behind the payment hash: proof the
 * invoice was paid. */
export function preimageMatches(preimage: Bytes, paymentHash: Bytes): boolean {
  return preimage.length === 32 && equal(sha256(preimage), paymentHash);
}
