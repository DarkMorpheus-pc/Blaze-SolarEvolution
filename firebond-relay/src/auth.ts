const HEX_RE = /^[0-9a-f]+$/i;
const ID_PREFIX = new TextEncoder().encode("fb-mb-id-v1:");

export function isValidHex(raw: string, expectedBytes?: number): boolean {
  if (typeof raw !== "string" || raw.length === 0 || raw.length % 2 !== 0) {
    return false;
  }
  if (expectedBytes !== undefined && raw.length !== expectedBytes * 2) {
    return false;
  }
  return HEX_RE.test(raw);
}

export function hexToBytes(hex: string): Uint8Array {
  if (!isValidHex(hex)) {
    throw new Error("Invalid hex encoding");
  }
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

export function ctEqualBytes(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) {
    return false;
  }
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a[i] ^ b[i];
  }
  return diff === 0;
}

/**
 * Verifies bearer mailbox capability in zero-knowledge:
 * `SHA-256("fb-mb-id-v1:" || hexToBytes(bearerHex))[0..16] === hexToBytes(mailboxId)`.
 * Relay never receives device identities, static keys, or pair_root_key.
 */
export async function verifyMailboxCapability(
  mailboxId: string,
  bearerHex: string
): Promise<boolean> {
  if (!isValidHex(mailboxId, 16) || !isValidHex(bearerHex, 32)) {
    return false;
  }
  const mailboxBytes = hexToBytes(mailboxId);
  const secretBytes = hexToBytes(bearerHex);
  const preimage = new Uint8Array(ID_PREFIX.length + secretBytes.length);
  preimage.set(ID_PREFIX, 0);
  preimage.set(secretBytes, ID_PREFIX.length);
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", preimage));
  return ctEqualBytes(digest.subarray(0, 16), mailboxBytes);
}
