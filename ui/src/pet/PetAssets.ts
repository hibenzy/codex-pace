import rawManifest from "./assets/manifest.json";
import { petAnimationClipId } from "./TaskAnimation.ts";
import type { PetState } from "./contracts.ts";

export type PetAssetClip = {
  asset: string;
  rowIndex: number;
  frameWidth: number;
  frameHeight: number;
  frameCount: number;
  fps: number;
  loop: boolean;
  anchor: { x: number; y: number };
  fallbackAsset: string;
};

type PetAssetManifest = {
  schemaVersion: number;
  skinId: string;
  displayName: string;
  license: string;
  states: Record<PetState, string>;
  clips: Record<string, PetAssetClip>;
};

export const petAssetManifest = rawManifest as unknown as PetAssetManifest;

const requiredStates: PetState[] = [
  "UNKNOWN",
  "UNCERTAIN",
  "RESTING",
  "ALARMED",
  "CAUTIOUS",
  "CALM",
  "PLAYFUL",
  "RESET_CELEBRATION",
];

function isLocalAsset(path: string): boolean {
  return path.startsWith("./") && !path.includes("..") && !path.includes(":") && !path.includes("\\");
}

export function isValidPetAssetManifest(): boolean {
  const candidate: unknown = rawManifest;
  if (candidate === null || typeof candidate !== "object" || Array.isArray(candidate)) return false;
  const manifest = candidate as Partial<PetAssetManifest>;
  if (manifest.schemaVersion !== 1 || !manifest.skinId || !manifest.displayName || !manifest.license) return false;
  if (!manifest.states || typeof manifest.states !== "object" || Array.isArray(manifest.states)) return false;
  if (!manifest.clips || typeof manifest.clips !== "object" || Array.isArray(manifest.clips)) return false;
  if (!requiredStates.every((state) => typeof manifest.states?.[state] === "string")) return false;
  if (!Object.values(manifest.states).every((clipId) => typeof clipId === "string" && Boolean(manifest.clips?.[clipId]))) return false;

  for (const value of Object.values(manifest.clips) as unknown[]) {
    if (!value || typeof value !== "object" || Array.isArray(value)) return false;
    const candidateClip = value as Partial<PetAssetClip>;
    if (!candidateClip.anchor || typeof candidateClip.anchor !== "object") return false;
    if (typeof candidateClip.asset !== "string" || typeof candidateClip.fallbackAsset !== "string") return false;
    if (typeof candidateClip.rowIndex !== "number" || typeof candidateClip.frameWidth !== "number" || typeof candidateClip.frameHeight !== "number" || typeof candidateClip.frameCount !== "number" || typeof candidateClip.fps !== "number") return false;
    if (typeof candidateClip.loop !== "boolean") return false;
    const clip = candidateClip as PetAssetClip;
    if (!isLocalAsset(clip.asset) || !isLocalAsset(clip.fallbackAsset)) return false;
    if (!Number.isInteger(clip.rowIndex) || clip.rowIndex < 0 || clip.rowIndex >= 11) return false;
    if (!Number.isInteger(clip.frameWidth) || clip.frameWidth <= 0 || clip.frameWidth * 8 > 1536) return false;
    if (!Number.isInteger(clip.frameHeight) || clip.frameHeight <= 0 || clip.frameHeight * 11 > 2288) return false;
    if (!Number.isInteger(clip.frameCount) || clip.frameCount <= 0 || clip.frameCount > 8) return false;
    if (!Number.isFinite(clip.fps) || clip.fps <= 0 || clip.fps > 15) return false;
    if (typeof clip.loop !== "boolean" || !Number.isFinite(clip.anchor.x) || !Number.isFinite(clip.anchor.y)) return false;
    if (clip.anchor.x < 0 || clip.anchor.x > 1 || clip.anchor.y < 0 || clip.anchor.y > 1) return false;
  }

  const celebration = manifest.clips[manifest.states.RESET_CELEBRATION];
  return celebration?.loop === false;
}

export function petClipForState(state: PetState): PetAssetClip | null {
  if (!isValidPetAssetManifest()) return null;
  return petAssetManifest.clips[petAssetManifest.states[state]] ?? null;
}

export function petClipForActivity(status: string | null, state: PetState, phase: number): PetAssetClip | null {
  if (!isValidPetAssetManifest()) return null;
  const clipId = petAnimationClipId(status, state, phase);
  return petAssetManifest.clips[clipId] ?? null;
}
