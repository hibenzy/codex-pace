import type {
  PetState,
  PresentationEvent,
  PresentationResult,
  PresentationSnapshotV1,
} from "./contracts.ts";

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function hasSnapshotShape(value: unknown): value is PresentationSnapshotV1 {
  if (!isObject(value) || !isObject(value.summary)) return false;
  return typeof value.schemaVersion === "number"
    && typeof value.streamId === "string"
    && value.streamId.length > 0
    && Number.isSafeInteger(value.revision)
    && Number(value.revision) >= 0
    && (value.capturedAt === null || Number.isSafeInteger(value.capturedAt))
    && Number.isSafeInteger(value.analyzedAt)
    && typeof value.monitoringPaused === "boolean"
    && typeof value.refreshInProgress === "boolean"
    && Array.isArray(value.windows)
    && Array.isArray(value.events)
    && typeof value.summary.quality === "string"
    && typeof value.summary.availability === "string"
    && typeof value.summary.reasonCode === "string"
    && (value.summary.selectedWindowId === null || typeof value.summary.selectedWindowId === "string")
    && (value.summary.classification === null || typeof value.summary.classification === "string");
}

export function petStateForSnapshot(value: unknown): PetState {
  if (!hasSnapshotShape(value) || value.schemaVersion !== 1) return "UNKNOWN";
  if (value.connection !== "connected" || value.summary.quality === "unavailable") return "UNKNOWN";
  if (value.summary.quality === "uncertain" || value.summary.quality === "stale") return "UNCERTAIN";
  if (value.summary.quality !== "reliable") return "UNKNOWN";
  if (value.summary.availability === "blocked" || value.summary.availability === "exhausted") {
    return "RESTING";
  }
  if (value.summary.availability !== "available") return "UNKNOWN";

  switch (value.summary.classification) {
    case "FAST": return "ALARMED";
    case "AHEAD": return "CAUTIOUS";
    case "ON_TRACK": return "CALM";
    case "SPARE": return "PLAYFUL";
    default: return "UNKNOWN";
  }
}

function validResetEvent(value: unknown): value is PresentationEvent {
  return isObject(value)
    && typeof value.id === "string"
    && typeof value.windowId === "string"
    && value.kind === "quota_reset_confirmed"
    && typeof value.occurredAt === "number";
}

/**
 * Tracks ordering and reset-event deduplication for one presentation stream.
 * Call bootstrap with the full command response before passing event updates to accept.
 */
export class PetPresenter {
  private current: PresentationSnapshotV1 | null = null;
  private readonly seenResetEventIds = new Set<string>();
  private readonly retiredStreamIds = new Set<string>();

  bootstrap(value: unknown): PresentationResult {
    if (!hasSnapshotShape(value) || value.schemaVersion !== 1) {
      if (this.current) this.retiredStreamIds.add(this.current.streamId);
      this.current = null;
      this.seenResetEventIds.clear();
      return this.result(false, true, "UNKNOWN", null);
    }

    if (this.current && this.current.streamId !== value.streamId) {
      this.retiredStreamIds.add(this.current.streamId);
    }
    this.retiredStreamIds.delete(value.streamId);
    this.current = value;
    this.seenResetEventIds.clear();
    for (const event of value.events) {
      if (validResetEvent(event)) this.seenResetEventIds.add(event.id);
    }
    return this.result(true, false, petStateForSnapshot(value), value);
  }

  accept(value: unknown): PresentationResult {
    if (!hasSnapshotShape(value) || value.schemaVersion !== 1) {
      this.current = null;
      return this.result(false, true, "UNKNOWN", null);
    }
    if (!this.current) {
      if (this.retiredStreamIds.has(value.streamId)) {
        return this.result(false, false, "UNKNOWN", null);
      }
      return this.result(false, true, "UNKNOWN", null);
    }
    if (value.streamId !== this.current.streamId) {
      if (this.retiredStreamIds.has(value.streamId)) {
        return this.result(false, false, petStateForSnapshot(this.current), this.current);
      }
      return this.result(false, true, "UNKNOWN", this.current);
    }
    if (value.revision <= this.current.revision) {
      return this.result(false, false, petStateForSnapshot(this.current), this.current);
    }

    this.current = value;
    const baseState = petStateForSnapshot(value);
    const newSelectedReset = value.events.find((event) => {
      if (!validResetEvent(event) || this.seenResetEventIds.has(event.id)) return false;
      this.seenResetEventIds.add(event.id);
      return event.windowId === value.summary.selectedWindowId;
    });

    const canCelebrate = value.connection === "connected"
      && value.summary.quality === "reliable"
      && (baseState === "CALM" || baseState === "PLAYFUL");
    return this.result(
      true,
      false,
      canCelebrate && newSelectedReset ? "RESET_CELEBRATION" : baseState,
      value,
    );
  }

  private result(
    accepted: boolean,
    requiresBootstrap: boolean,
    petState: PetState,
    snapshot: PresentationSnapshotV1 | null,
  ): PresentationResult {
    return { accepted, requiresBootstrap, petState, snapshot };
  }
}
