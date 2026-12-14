import assert from "node:assert/strict";
import { register } from "node:module";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";

register("./cf_loader.mjs", import.meta.url);

const { verifyMailboxCapability } = await import("../.dist-test/auth.js");
const { FireBondRelayRoom, MAX_MAILBOX_ENVELOPES } = await import("../.dist-test/relay_room.js");
const workerModule = await import("../.dist-test/index.js");
const worker = workerModule.default;

// Exact deterministic Rust KAT vectors emitted by `blaze-firebond kat-vectors`
const RUST_KAT = {
  mailbox_id: "2d3ac9439450d3ac9d87a70a8c1bc3b8",
  mailbox_secret_hex: "70569e4ccaefdbc429156d1a991c6e413a85c8a5da0d0318d618b407f77d7b3a",
  relay_envelope: {
    version: 1,
    mailbox_id: "2d3ac9439450d3ac9d87a70a8c1bc3b8",
    envelope_id: "fb-env-kat-1",
    sender_tag: "9f32364410996ae4",
    nonce_hex: "2a2a2a2a2a2a2a2a2a2a2a2a",
    ciphertext_hex:
      "e48b5c64cbe4dbf4f04ce820aa923801486c31f817bd20ac3ed2411be229f897" +
      "0a0458b74b4bafa5eeb0c1fc5d3e42ce8652faac9c8f5c710663dc96eee822aa",
    tag_hex: "afa8e8998fed2afcca54515928dea56d",
    created_at_ms: 1765000000000,
  },
};

function createSqliteStorageAdapter() {
  const db = new DatabaseSync(":memory:");
  let currentAlarm = null;
  return {
    sql: {
      exec(query, ...bindings) {
        const hasSelect = /^\s*SELECT/i.test(query);
        if (hasSelect) {
          const stmt = db.prepare(query);
          const rows = stmt.all(...bindings);
          return { toArray: () => rows };
        }
        if (bindings.length === 0) {
          db.exec(query);
        } else {
          const stmt = db.prepare(query);
          stmt.run(...bindings);
        }
        return { toArray: () => [] };
      },
    },
    async setAlarm(ts) {
      currentAlarm = ts;
    },
    async deleteAlarm() {
      currentAlarm = null;
    },
    getAlarmValue: () => currentAlarm,
    close: () => db.close(),
  };
}

function createRoomEnv() {
  const rooms = new Map();
  return {
    FIREBOND_RELAY: {
      getByName(name) {
        if (!rooms.has(name)) {
          const storage = createSqliteStorageAdapter();
          const initPromises = [];
          const ctx = {
            storage,
            blockConcurrencyWhile(fn) {
              const p = Promise.resolve().then(fn);
              initPromises.push(p);
              return p;
            },
            getWebSockets() {
              return [];
            },
            acceptWebSocket() {},
          };
          const room = new FireBondRelayRoom(ctx, {});
          rooms.set(name, { room, initPromises, storage });
        }
        const entry = rooms.get(name);
        return {
          async enqueueEnvelope(env) {
            await Promise.all(entry.initPromises);
            return entry.room.enqueueEnvelope(env);
          },
          async pollEnvelopes(limit) {
            await Promise.all(entry.initPromises);
            return entry.room.pollEnvelopes(limit);
          },
          async ackEnvelopes(ids) {
            await Promise.all(entry.initPromises);
            return entry.room.ackEnvelopes(ids);
          },
          async fetch(req) {
            await Promise.all(entry.initPromises);
            return entry.room.fetch(req);
          },
          async runAlarm() {
            await Promise.all(entry.initPromises);
            return entry.room.alarm();
          },
          storage: entry.storage,
        };
      },
    },
  };
}

test("verifyMailboxCapability matches exact Rust KAT mailbox derivation and rejects tampering", async () => {
  assert.equal(
    await verifyMailboxCapability(RUST_KAT.mailbox_id, RUST_KAT.mailbox_secret_hex),
    true
  );
  const flipped =
    (RUST_KAT.mailbox_secret_hex.startsWith("7") ? "6" : "7") +
    RUST_KAT.mailbox_secret_hex.slice(1);
  assert.equal(await verifyMailboxCapability(RUST_KAT.mailbox_id, flipped), false);
  assert.equal(await verifyMailboxCapability("not-hex", RUST_KAT.mailbox_secret_hex), false);
  assert.equal(await verifyMailboxCapability(RUST_KAT.mailbox_id, "abcd"), false);
});

test("Worker fetch enforces capability auth, bounded payload, enqueue -> poll -> ack SQLite roundtrip", async () => {
  const env = createRoomEnv();

  // 1. Health endpoint
  const healthRes = await worker.fetch(new Request("https://relay.test/health"), env);
  assert.equal(healthRes.status, 200);
  const healthJson = await healthRes.json();
  assert.equal(healthJson.zero_knowledge, true);

  // 2. Unauthenticated poll returns 401
  const noAuthRes = await worker.fetch(
    new Request(`https://relay.test/v1/mailbox/${RUST_KAT.mailbox_id}/poll`),
    env
  );
  assert.equal(noAuthRes.status, 401);

  // 3. Wrong bearer secret returns 403
  const badAuthRes = await worker.fetch(
    new Request(`https://relay.test/v1/mailbox/${RUST_KAT.mailbox_id}/poll`, {
      headers: { Authorization: `Bearer ${"aa".repeat(32)}` },
    }),
    env
  );
  assert.equal(badAuthRes.status, 403);

  // 4. Valid enqueue stores opaque ciphertext in SQLite DO
  const authHeader = {
    Authorization: `Bearer ${RUST_KAT.mailbox_secret_hex}`,
    "Content-Type": "application/json",
  };
  const enqRes = await worker.fetch(
    new Request(`https://relay.test/v1/mailbox/${RUST_KAT.mailbox_id}/enqueue`, {
      method: "POST",
      headers: authHeader,
      body: JSON.stringify(RUST_KAT.relay_envelope),
    }),
    env
  );
  assert.equal(enqRes.status, 200);
  const enqJson = await enqRes.json();
  assert.equal(enqJson.ok, true);
  assert.equal(enqJson.stored, 1);

  // Duplicate idempotent delivery
  const dupRes = await worker.fetch(
    new Request(`https://relay.test/v1/mailbox/${RUST_KAT.mailbox_id}/enqueue`, {
      method: "POST",
      headers: authHeader,
      body: JSON.stringify(RUST_KAT.relay_envelope),
    }),
    env
  );
  assert.equal((await dupRes.json()).duplicate, true);

  // 5. Poll returns exact ciphertext unchanged
  const pollRes = await worker.fetch(
    new Request(`https://relay.test/v1/mailbox/${RUST_KAT.mailbox_id}/poll`, {
      headers: { Authorization: `Bearer ${RUST_KAT.mailbox_secret_hex}` },
    }),
    env
  );
  assert.equal(pollRes.status, 200);
  const pollJson = await pollRes.json();
  assert.equal(pollJson.envelopes.length, 1);
  assert.equal(pollJson.envelopes[0].envelope_id, "fb-env-kat-1");
  assert.equal(pollJson.envelopes[0].ciphertext_hex, RUST_KAT.relay_envelope.ciphertext_hex);

  // 6. Ack deletes envelope and clears alarm
  const ackRes = await worker.fetch(
    new Request(`https://relay.test/v1/mailbox/${RUST_KAT.mailbox_id}/ack`, {
      method: "POST",
      headers: authHeader,
      body: JSON.stringify({ envelope_ids: ["fb-env-kat-1"] }),
    }),
    env
  );
  assert.equal(ackRes.status, 200);
  assert.equal((await ackRes.json()).deleted, 1);

  const pollEmpty = await worker.fetch(
    new Request(`https://relay.test/v1/mailbox/${RUST_KAT.mailbox_id}/poll`, {
      headers: { Authorization: `Bearer ${RUST_KAT.mailbox_secret_hex}` },
    }),
    env
  );
  assert.equal((await pollEmpty.json()).envelopes.length, 0);

  // 7. Oversized Content-Length rejected with 413
  const bigRes = await worker.fetch(
    new Request(`https://relay.test/v1/mailbox/${RUST_KAT.mailbox_id}/enqueue`, {
      method: "POST",
      headers: {
        ...authHeader,
        "Content-Length": "900000",
      },
      body: "{}",
    }),
    env
  );
  assert.equal(bigRes.status, 413);
});

test("Durable Object enforces 100-envelope FIFO cap, 256 KiB ciphertext cap, and TTL alarm cleanup", async () => {
  const env = createRoomEnv();
  const stub = env.FIREBOND_RELAY.getByName(RUST_KAT.mailbox_id);

  // Reject >256 KiB ciphertext
  const oversized = await stub.enqueueEnvelope({
    ...RUST_KAT.relay_envelope,
    envelope_id: "too-big",
    ciphertext_hex: "aa".repeat(262_145),
  });
  assert.equal(oversized.ok, false);

  // Insert 105 envelopes -> FIFO keeps newest 100
  for (let i = 0; i < MAX_MAILBOX_ENVELOPES + 5; i++) {
    const r = await stub.enqueueEnvelope({
      ...RUST_KAT.relay_envelope,
      envelope_id: `env-${i}`,
    });
    assert.equal(r.ok, true);
  }
  const polled = await stub.pollEnvelopes(200);
  assert.equal(polled.envelopes.length, MAX_MAILBOX_ENVELOPES);
  assert.equal(polled.envelopes[0].envelope_id, "env-5");
  assert.equal(polled.envelopes[MAX_MAILBOX_ENVELOPES - 1].envelope_id, "env-104");

  // Expire all rows in SQLite and fire alarm()
  stub.storage.sql.exec("UPDATE envelopes SET expires_at_ms = 1");
  await stub.runAlarm();
  assert.equal((await stub.pollEnvelopes(200)).envelopes.length, 0);
  assert.equal(stub.storage.getAlarmValue(), null);
});
