import type { PetState } from "./contracts.ts";

export type TaskAnimationClipId =
  | "work"
  | "review"
  | "idle"
  | "failed"
  | "waiting"
  | "running-right"
  | "running-left"
  | "jumping"
  | "waving";

export function taskActivityAt<T>(activities: readonly T[], index: number): T | null {
  if (activities.length === 0) return null;
  const safeIndex = Number.isFinite(index) ? Math.max(0, Math.floor(index)) : 0;
  return activities[safeIndex % activities.length];
}

export function taskActivitiesForDisplay<T extends { title: string }>(activities: readonly T[]): readonly T[] {
  const titledActivities = activities.filter((activity) => activity.title.trim().length > 0);
  return titledActivities.length > 0 ? titledActivities : activities.slice(-1);
}

const taskAnimations: Record<string, readonly TaskAnimationClipId[]> = {
  running: ["work", "running-right", "running-left", "jumping"],
  needsInput: ["review", "waiting", "idle"],
  ready: ["idle", "running-left", "jumping"],
  interrupted: ["failed", "review", "waiting"],
};

const stateAnimations: Record<PetState, readonly TaskAnimationClipId[]> = {
  UNKNOWN: ["waiting", "idle", "review"],
  UNCERTAIN: ["waiting", "review", "idle"],
  RESTING: ["idle"],
  ALARMED: ["failed", "running-right", "running-left"],
  CAUTIOUS: ["review", "waiting", "idle"],
  CALM: ["idle", "running-left", "review"],
  PLAYFUL: ["jumping", "running-right", "running-left"],
  RESET_CELEBRATION: ["waving"],
};

function clipAtPhase(clips: readonly TaskAnimationClipId[], phase: number): TaskAnimationClipId {
  const safePhase = Number.isFinite(phase) ? Math.max(0, Math.floor(phase)) : 0;
  return clips[safePhase % clips.length];
}

export function taskAnimationClipId(status: string, phase = 0): TaskAnimationClipId | null {
  const clips = taskAnimations[status];
  return clips ? clipAtPhase(clips, phase) : null;
}

export function petAnimationClipId(
  taskStatus: string | null,
  state: PetState,
  phase: number,
): TaskAnimationClipId {
  if (state === "RESET_CELEBRATION") return "waving";
  const taskClip = taskStatus ? taskAnimationClipId(taskStatus, phase) : null;
  return taskClip ?? clipAtPhase(stateAnimations[state], phase);
}
