import { useEffect, useState } from "react";
import type { Tracking } from "../bindings/Tracking";
import { errorMessage } from "./api";

/** Loads again whenever `tracking` changes, and keeps showing the old data
    until then. `load` must be the same function on every render. */
export function useHistory<T>(load: () => Promise<T>, tracking: Tracking | null) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!tracking) return;
    let current = true;
    load().then(
      (next) => {
        if (!current) return;
        setData(next);
        setError(null);
      },
      (failure: unknown) => current && setError(errorMessage(failure)),
    );
    return () => {
      current = false;
    };
  }, [load, tracking]);

  return { data, error };
}
