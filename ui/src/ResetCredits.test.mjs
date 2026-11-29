import test from "node:test";
import assert from "node:assert/strict";
import { resetCreditExpiry, resetCreditsView } from "./ResetCredits.ts";

test("reset-credit summary distinguishes missing, empty, partial, and complete details", () => {
  assert.equal(resetCreditsView(null).notice, "not-reported");
  assert.equal(resetCreditsView({ availableCount: null, credits: null }).notice, "count-unavailable");
  assert.equal(resetCreditsView({ availableCount: 0, credits: [] }).notice, "none");
  assert.equal(resetCreditsView({ availableCount: 2, credits: null }).notice, "details-unavailable");
  assert.equal(resetCreditsView({ availableCount: 2, credits: [] }).notice, "details-unavailable");
  assert.equal(resetCreditsView({ availableCount: 2, credits: [{}, {}] }).notice, "details-complete");
  assert.equal(resetCreditsView({ availableCount: 3, credits: [{}, {}] }).notice, "details-partial");
  assert.equal(resetCreditsView({ availableCount: 0, credits: [{}] }).notice, "details-inconsistent");
  assert.equal(resetCreditsView({ availableCount: 1, credits: [{}, {}] }).notice, "details-inconsistent");
});

test("reset-credit count never converts an invalid or unsafe value to zero", () => {
  assert.equal(resetCreditsView({ availableCount: -1, credits: null }).availableCount, null);
  assert.equal(resetCreditsView({ availableCount: Number.MAX_SAFE_INTEGER + 1, credits: null }).availableCount, null);
});

test("expiry distinguishes a date, no expiry, and an omitted or invalid timestamp", () => {
  assert.deepEqual(resetCreditExpiry(1_900_604_800), { kind: "at", unixSeconds: 1_900_604_800 });
  assert.deepEqual(resetCreditExpiry(null), { kind: "never" });
  assert.deepEqual(resetCreditExpiry(undefined), { kind: "unknown" });
  assert.deepEqual(resetCreditExpiry(Number.NaN), { kind: "unknown" });
});
