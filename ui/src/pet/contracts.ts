export type PetState =
  | "UNKNOWN"
  | "UNCERTAIN"
  | "RESTING"
  | "ALARMED"
  | "CAUTIOUS"
  | "CALM"
  | "PLAYFUL"
  | "RESET_CELEBRATION";

export type PresentationQuality = "reliable" | "uncertain" | "stale" | "unavailable";
export type QuotaAvailability = "available" | "blocked" | "exhausted" | "unknown";
export type PresentationConnection = "connected" | "reconnecting" | "unavailable";
export type PaceClassification = "SPARE" | "ON_TRACK" | "AHEAD" | "FAST" | "UNAVAILABLE";

export type CorePetSummary = {
  selectedWindowId: string | null;
  quality: PresentationQuality;
  availability: QuotaAvailability;
  classification: PaceClassification | null;
  reasonCode: string;
};

export type PresentationEvent = {
  id: string;
  windowId: string;
  kind: "quota_reset_confirmed";
  occurredAt: number;
};

export type PresentationSnapshotV1 = {
  schemaVersion: number;
  streamId: string;
  revision: number;
  capturedAt: number | null;
  analyzedAt: number;
  monitoringPaused: boolean;
  refreshInProgress: boolean;
  connection: PresentationConnection | string;
  summary: CorePetSummary;
  windows: Array<{
    windowId: string;
    key: { limitId: string; slot: string };
    limitName: string | null;
    usedPercent: number;
    durationMinutes: number | null;
    analysis?: { elapsedFraction: number | null };
  }>;
  events: PresentationEvent[];
};

export type PresentationResult = {
  accepted: boolean;
  requiresBootstrap: boolean;
  petState: PetState;
  snapshot: PresentationSnapshotV1 | null;
};
