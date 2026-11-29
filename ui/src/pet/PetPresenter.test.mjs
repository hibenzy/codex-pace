import assert from "node:assert/strict";
import test from "node:test";
import { PetPresenter, petStateForSnapshot } from "./PetPresenter.ts";

function snapshot({
  streamId = "stream-a",
  revision = 1,
  connection = "connected",
  quality = "reliable",
  availability = "available",
  classification = "ON_TRACK",
  selectedWindowId = "5:codex:primary",
  events = [],
  monitoringPaused = false,
  refreshInProgress = false,
  schemaVersion = 1,
} = {}) {
  return {
    schemaVersion,
    streamId,
    revision,
    capturedAt: 100,
    analyzedAt: 120,
    monitoringPaused,
    refreshInProgress,
    connection,
    summary: { selectedWindowId, quality, availability, classification, reasonCode: "test" },
    windows: [{ windowId: selectedWindowId, usedPercent: 25 }],
    events,
  };
}

test("maps every documented base state", () => {
  assert.equal(petStateForSnapshot(null), "UNKNOWN");
  assert.equal(petStateForSnapshot(snapshot({ connection: "reconnecting" })), "UNKNOWN");
  assert.equal(petStateForSnapshot(snapshot({ quality: "unavailable" })), "UNKNOWN");
  assert.equal(petStateForSnapshot(snapshot({ quality: "stale" })), "UNCERTAIN");
  assert.equal(petStateForSnapshot(snapshot({ quality: "uncertain" })), "UNCERTAIN");
  assert.equal(petStateForSnapshot(snapshot({ availability: "blocked" })), "RESTING");
  assert.equal(petStateForSnapshot(snapshot({ availability: "exhausted" })), "RESTING");
  assert.equal(petStateForSnapshot(snapshot({ classification: "FAST" })), "ALARMED");
  assert.equal(petStateForSnapshot(snapshot({ classification: "AHEAD" })), "CAUTIOUS");
  assert.equal(petStateForSnapshot(snapshot({ classification: "ON_TRACK" })), "CALM");
  assert.equal(petStateForSnapshot(snapshot({ classification: "SPARE" })), "PLAYFUL");
});

test("applies quality and availability precedence before pace classification", () => {
  assert.equal(
    petStateForSnapshot(snapshot({ quality: "stale", availability: "blocked", classification: "FAST" })),
    "UNCERTAIN",
  );
  assert.equal(
    petStateForSnapshot(snapshot({ quality: "reliable", availability: "exhausted", classification: "FAST" })),
    "RESTING",
  );
  assert.equal(petStateForSnapshot(snapshot({ availability: "unknown" })), "UNKNOWN");
  assert.equal(petStateForSnapshot(snapshot({ classification: "FUTURE_ENUM" })), "UNKNOWN");
  assert.equal(petStateForSnapshot(snapshot({ quality: "future_quality" })), "UNKNOWN");
  assert.equal(petStateForSnapshot(snapshot({ schemaVersion: 2 })), "UNKNOWN");
});

test("ignores service flags when mapping semantic state", () => {
  assert.equal(
    petStateForSnapshot(snapshot({ classification: "SPARE", monitoringPaused: true, refreshInProgress: true })),
    "PLAYFUL",
  );
});

test("bootstrap suppresses historical reset events and revision ordering rejects stale updates", () => {
  const presenter = new PetPresenter();
  const historical = snapshot({
    events: [{ id: "reset-1", windowId: "5:codex:primary", kind: "quota_reset_confirmed", occurredAt: 110 }],
  });
  assert.equal(presenter.bootstrap(historical).petState, "CALM");
  assert.equal(presenter.accept(snapshot({ revision: 1 })).accepted, false);
  assert.equal(presenter.accept(snapshot({ revision: 2, events: historical.events })).petState, "CALM");
});

test("new confirmed reset is transient, selected-window-only, and deduplicated", () => {
  const presenter = new PetPresenter();
  presenter.bootstrap(snapshot({ classification: "PLAYFUL" }));
  const event = { id: "reset-2", windowId: "5:codex:primary", kind: "quota_reset_confirmed", occurredAt: 130 };
  assert.equal(presenter.accept(snapshot({ revision: 2, classification: "ON_TRACK", events: [event] })).petState, "RESET_CELEBRATION");
  assert.equal(presenter.accept(snapshot({ revision: 3, classification: "SPARE", events: [event] })).petState, "PLAYFUL");
  const otherWindow = { ...event, id: "reset-3", windowId: "5:codex:other" };
  assert.equal(presenter.accept(snapshot({ revision: 4, classification: "ON_TRACK", events: [otherWindow] })).petState, "CALM");
});

test("blocked, uncertain, reconnecting, and fast snapshots interrupt celebration", () => {
  const presenter = new PetPresenter();
  presenter.bootstrap(snapshot({ classification: "ON_TRACK" }));
  const event = { id: "reset-4", windowId: "5:codex:primary", kind: "quota_reset_confirmed", occurredAt: 140 };
  assert.equal(presenter.accept(snapshot({ revision: 2, classification: "FAST", events: [event] })).petState, "ALARMED");
  assert.equal(presenter.accept(snapshot({ revision: 3, quality: "stale", events: [event] })).petState, "UNCERTAIN");
  assert.equal(presenter.accept(snapshot({ revision: 4, availability: "blocked", events: [event] })).petState, "RESTING");
  assert.equal(presenter.accept(snapshot({ revision: 5, connection: "reconnecting", events: [event] })).petState, "UNKNOWN");
});

test("a new backend stream requires bootstrap and suppresses its initial reset events", () => {
  const presenter = new PetPresenter();
  presenter.bootstrap(snapshot());
  const restarted = snapshot({
    streamId: "stream-b",
    revision: 1,
    classification: "SPARE",
    events: [{ id: "reset-old", windowId: "5:codex:primary", kind: "quota_reset_confirmed", occurredAt: 150 }],
  });
  const result = presenter.accept(restarted);
  assert.equal(result.requiresBootstrap, true);
  assert.equal(result.petState, "UNKNOWN");
  assert.equal(presenter.bootstrap(restarted).petState, "PLAYFUL");
  assert.equal(presenter.accept(snapshot({ streamId: "stream-b", revision: 2, events: restarted.events })).petState, "CALM");
});
