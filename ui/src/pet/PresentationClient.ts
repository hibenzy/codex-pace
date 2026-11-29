import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { PetPresenter } from "./PetPresenter.ts";
import type { PresentationResult, PresentationSnapshotV1 } from "./contracts.ts";

type PresentationBridge = {
  listen: (
    eventName: string,
    callback: (event: { payload: unknown }) => void,
  ) => Promise<() => void>;
  invoke: (commandName: string) => Promise<unknown>;
};

/** Subscribe first, then fetch a full bootstrap snapshot, so no update can be lost. */
export async function subscribePresentation(
  onUpdate: (result: PresentationResult) => void,
): Promise<() => void> {
  return subscribePresentationWith({ listen, invoke }, onUpdate);
}

export async function subscribePresentationWith(
  bridge: PresentationBridge,
  onUpdate: (result: PresentationResult) => void,
): Promise<() => void> {
  const presenter = new PetPresenter();
  let stopped = false;
  let bootstrapped = false;
  let initializing = true;
  let bootstrapInProgress = false;
  let pending: unknown[] = [];

  const processPending = () => {
    const items = pending;
    pending = [];
    for (const [index, item] of items.entries()) {
      if (!bootstrapped || stopped) break;
      const result = presenter.accept(item);
      if (result.requiresBootstrap) {
        const recovered = presenter.bootstrap(item);
        if (recovered.accepted) onUpdate(recovered);
        pending.push(...items.slice(index + 1));
        processPending();
        return;
      }
      if (result.accepted) onUpdate(result);
    }
  };

  const bootstrap = async (fallback?: unknown) => {
    if (bootstrapInProgress || stopped) return;
    bootstrapInProgress = true;
    bootstrapped = false;
    try {
      let initial: unknown;
      try {
        initial = await bridge.invoke("get_presentation_snapshot") as PresentationSnapshotV1;
      } catch (error) {
        if (fallback === undefined) throw error;
        initial = fallback;
      }
      if (stopped) return;
      onUpdate(presenter.bootstrap(initial));
      bootstrapped = true;
    } catch {
      const recoverySnapshot = fallback ?? pending.shift();
      if (recoverySnapshot !== undefined && !stopped) {
        onUpdate(presenter.bootstrap(recoverySnapshot));
        bootstrapped = true;
      } else if (!stopped) {
        onUpdate(presenter.bootstrap(null));
      }
    } finally {
      bootstrapInProgress = false;
      if (bootstrapped && !stopped) processPending();
    }
  };

  const unlisten = await bridge.listen("presentation-updated", (event) => {
    if (stopped) return;
    if (!bootstrapped) {
      pending.push(event.payload);
      if (!initializing && !bootstrapInProgress) void bootstrap(event.payload);
      return;
    }
    const result = presenter.accept(event.payload);
    if (result.requiresBootstrap) {
      const recovered = presenter.bootstrap(event.payload);
      if (recovered.accepted) onUpdate(recovered);
    } else if (result.accepted) {
      onUpdate(result);
    }
  });
  initializing = false;
  await bootstrap();

  return () => {
    stopped = true;
    pending = [];
    unlisten?.();
  };
}
