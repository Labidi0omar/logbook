import { useCallback, useEffect, useRef, useState } from "react";
import type { Settings } from "../bindings/Settings";
import { api, errorMessage } from "./api";

export type SaveSettings = (change: Partial<Settings>) => Promise<void>;

export function useSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const latest = useRef<Settings | null>(null);
  const queue = useRef<Promise<void>>(Promise.resolve());

  const accept = useCallback((next: Settings) => {
    latest.current = next;
    setSettings(next);
  }, []);

  useEffect(() => {
    api.getSettings().then(accept, (error: unknown) => setLoadError(errorMessage(error)));
  }, [accept]);

  /** Saves run one after another, so two quick edits can't undo each other. */
  const save = useCallback<SaveSettings>(
    (change) => {
      const result = queue.current.then(async () => {
        if (latest.current) accept(await api.saveSettings({ ...latest.current, ...change }));
      });
      queue.current = result.catch(() => undefined);
      return result;
    },
    [accept],
  );

  return { settings, loadError, save };
}
