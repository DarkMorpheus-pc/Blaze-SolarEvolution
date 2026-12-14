import { isValidHex, verifyMailboxCapability } from "./auth.js";
import { FireBondRelayRoom } from "./relay_room.js";
import type { Env, RelayEnvelopePayload } from "./types.js";

export { FireBondRelayRoom };

const MAX_BODY_BYTES = 560_000; // Covers 256 KiB ciphertext encoded as hex (~524 KB) + envelope metadata

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json",
      "Cache-Control": "no-store",
    },
  });
}

async function readBoundedJson<T>(request: Request, maxBytes: number): Promise<T | "TOO_LARGE" | "BAD_JSON"> {
  const clHeader = request.headers.get("Content-Length");
  if (clHeader !== null) {
    const parsedLen = Number(clHeader);
    if (Number.isFinite(parsedLen) && parsedLen > maxBytes) {
      return "TOO_LARGE";
    }
  }
  if (!request.body) {
    return "BAD_JSON";
  }
  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) {
        break;
      }
      total += value.byteLength;
      if (total > maxBytes) {
        await reader.cancel();
        return "TOO_LARGE";
      }
      chunks.push(value);
    }
  } catch {
    return "BAD_JSON";
  }

  const combined = new Uint8Array(total);
  let offset = 0;
  for (const c of chunks) {
    combined.set(c, offset);
    offset += c.byteLength;
  }
  try {
    return JSON.parse(new TextDecoder().decode(combined)) as T;
  } catch {
    return "BAD_JSON";
  }
}

function extractBearerHex(request: Request): string | null {
  const auth = request.headers.get("Authorization");
  if (!auth) {
    return null;
  }
  const match = /^Bearer\s+([0-9a-fA-F]+)$/i.exec(auth.trim());
  return match ? match[1] : null;
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const path = url.pathname;

    if (request.method === "GET" && path === "/health") {
      return jsonResponse({
        ok: true,
        service: "blaze-firebond-relay",
        zero_knowledge: true,
        cipher: "X25519+HKDF-SHA256+ChaCha20-Poly1305",
      });
    }

    const match = /^\/v1\/mailbox\/([^/]+)\/(enqueue|poll|ack|ws)$/.exec(path);
    if (!match) {
      return jsonResponse({ error: "Not found" }, 404);
    }
    const mailboxId = match[1].toLowerCase();
    const action = match[2];

    if (!isValidHex(mailboxId, 16)) {
      return jsonResponse({ error: "Invalid mailbox id format" }, 400);
    }

    const stub = env.FIREBOND_RELAY.getByName(mailboxId);

    // WebSocket upgrade verifies capability via first auth frame inside DO
    if (request.method === "GET" && action === "ws") {
      if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
        return jsonResponse({ error: "Expected WebSocket upgrade" }, 426);
      }
      const doUrl = new URL(request.url);
      doUrl.searchParams.set("mailbox_id", mailboxId);
      return stub.fetch(new Request(doUrl.toString(), request));
    }

    const bearer = extractBearerHex(request);
    if (!bearer) {
      return jsonResponse({ error: "Missing Authorization Bearer capability" }, 401);
    }
    const authorized = await verifyMailboxCapability(mailboxId, bearer);
    if (!authorized) {
      return jsonResponse({ error: "Invalid mailbox capability" }, 403);
    }

    if (request.method === "POST" && action === "enqueue") {
      const parsed = await readBoundedJson<RelayEnvelopePayload>(request, MAX_BODY_BYTES);
      if (parsed === "TOO_LARGE") {
        return jsonResponse({ error: "Envelope exceeds maximum size" }, 413);
      }
      if (parsed === "BAD_JSON") {
        return jsonResponse({ error: "Invalid JSON body" }, 400);
      }
      if (!parsed.mailbox_id || parsed.mailbox_id.toLowerCase() !== mailboxId) {
        return jsonResponse({ error: "Envelope mailbox_id mismatch" }, 400);
      }
      const result = await stub.enqueueEnvelope(parsed);
      return jsonResponse(result, result.ok ? 200 : 400);
    }

    if (request.method === "GET" && action === "poll") {
      const limitParam = Number(url.searchParams.get("limit") ?? "100");
      const result = await stub.pollEnvelopes(Number.isFinite(limitParam) ? limitParam : 100);
      return jsonResponse(result, 200);
    }

    if (request.method === "POST" && action === "ack") {
      const parsed = await readBoundedJson<{ envelope_ids?: string[] }>(request, 32_768);
      if (parsed === "TOO_LARGE") {
        return jsonResponse({ error: "Ack body too large" }, 413);
      }
      if (parsed === "BAD_JSON" || !Array.isArray(parsed.envelope_ids)) {
        return jsonResponse({ error: "Invalid ack payload" }, 400);
      }
      const result = await stub.ackEnvelopes(parsed.envelope_ids);
      return jsonResponse(result, 200);
    }

    return jsonResponse({ error: "Method not allowed" }, 405);
  },
};
