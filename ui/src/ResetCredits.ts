export type ResetCreditDetail = {
  resetType: string | null;
  status: string | null;
  grantedAt: number | null;
  expiresAt?: number | null;
};

export type ResetCreditsSummary = {
  availableCount: number | null;
  credits: ResetCreditDetail[] | null;
};

export type ResetCreditsNotice =
  | "not-reported"
  | "count-unavailable"
  | "none"
  | "details-unavailable"
  | "details-partial"
  | "details-complete"
  | "details-inconsistent";

export function resetCreditsView(summary: ResetCreditsSummary | null | undefined) {
  const candidateCount = summary?.availableCount;
  const availableCount = Number.isSafeInteger(candidateCount) && candidateCount! >= 0
    ? candidateCount!
    : null;
  const credits = summary?.credits ?? null;

  let notice: ResetCreditsNotice;
  if (!summary) notice = "not-reported";
  else if (availableCount === null) notice = "count-unavailable";
  else if (availableCount === 0 && !credits?.length) notice = "none";
  else if (availableCount === 0) notice = "details-inconsistent";
  else if (!credits?.length) notice = "details-unavailable";
  else if (credits.length > availableCount) notice = "details-inconsistent";
  else if (credits.length < availableCount) notice = "details-partial";
  else notice = "details-complete";

  return { availableCount, credits, notice };
}

export function resetCreditExpiry(expiresAt: number | null | undefined) {
  if (expiresAt === null) return { kind: "never" as const };
  if (expiresAt === undefined || !Number.isSafeInteger(expiresAt) || expiresAt < 0) {
    return { kind: "unknown" as const };
  }
  return { kind: "at" as const, unixSeconds: expiresAt };
}
