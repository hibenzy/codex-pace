import assert from "node:assert/strict";
import test from "node:test";
import { subscribePresentationWith } from "./PresentationClient.ts";

function snapshot(revision, classification = "ON_TRACK", streamId = "stream-a") {
  return {
    schemaVersion: 1,
    streamId,
    revision,
    capturedAt: 100,
    analyzedAt: 120,
    monitoringPaused: false,
    refreshInProgress: false,
    connection: "connected",
    summary: {
      selectedWindowId: "5:codex:primary",
      quality: "reliable",
      availability: "available",
      classification,
      reasonCode: "test",
    },
    windows: [{ windowId: "5:codex:primary", usedPercent: 20 }],
    events: [],
  };
}

test("subscribes before bootstrap and applies buffered newer full snapshots in order", async () => {
  let listener;
  let subscribed = false;
  const results = [];
  const stop = await subscribePresentationWith({
    listen: async (name, callback) => {
      assert.equal(name, "presentation-updated");
      subscribed = true;
      listener = callback;
      return () => { listener = undefined; };
    },
    invoke: async (name) => {
      assert.equal(name, "get_presentation_snapshot");
      assert.equal(subscribed, true);
      listener({ payload: snapshot(3, "SPARE") });
      listener({ payload: snapshot(2, "AHEAD") });
      return snapshot(1);
    },
  }, (result) => results.push(result));

  assert.deepEqual(results.map((result) => [result.snapshot?.revision, result.petState]), [
    [1, "CALM"],
    [3, "PLAYFUL"],
  ]);
  stop();
  assert.equal(listener, undefined);
});

test("a full snapshot from a restarted backend bootstraps the new stream", async () => {
  let listener;
  let bootstrapCount = 0;
  const results = [];
  await subscribePresentationWith({
    listen: async (_name, callback) => {
      listener = callback;
      return () => { listener = undefined; };
    },
    invoke: async () => { bootstrapCount += 1; return snapshot(1); },
  }, (result) => results.push(result));

  listener({ payload: snapshot(2, "ON_TRACK", "stream-b") });
  assert.equal(bootstrapCount, 1);
  assert.equal(results.at(-1).snapshot.streamId, "stream-b");
  assert.equal(results.at(-1).snapshot.revision, 2);
  assert.equal(results.at(-1).petState, "CALM");

  listener({ payload: snapshot(20, "FAST", "stream-a") });
  assert.equal(results.at(-1).snapshot.streamId, "stream-b");
  assert.equal(results.at(-1).petState, "CALM");
});

test("a full event snapshot recovers when the bootstrap command fails", async () => {
  const results = [];
  await subscribePresentationWith({
    listen: async (_name, callback) => {
      callback({ payload: snapshot(2, "AHEAD") });
      return () => {};
    },
    invoke: async () => { throw new Error("command temporarily unavailable"); },
  }, (result) => results.push(result));

  await new Promise((resolve) => globalThis.setTimeout(resolve, 0));
  assert.equal(results.at(-1).petState, "CAUTIOUS");
  assert.equal(results.at(-1).snapshot.revision, 2);
});
