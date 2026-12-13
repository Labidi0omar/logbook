import { useEffect, useState } from "react";
import type { Repos } from "../bindings/Repos";
import type { Tracking } from "../bindings/Tracking";
import { api, errorMessage } from "./api";

const AGAIN_MS = 20_000;

/** The state of all repos, read again while it is shown. Logbook only notices
    new commits by itself, not files that are being edited. */
export function useRepos(tracking: Tracking | null) {
  const [data, setData] = useState<Repos | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!tracking) return;
    let current = true;
    let loading = false;
    const load = () => {
      if (loading || document.hidden) return;
      loading = true;
      api
        .getRepos()
        .then(
          (next) => {
            if (!current) return;
            setData(next);
            setError(null);
          },
          (failure: unknown) => current && setError(errorMessage(failure)),
        )
        .finally(() => {
          loading = false;
        });
    };
    load();
    const interval = setInterval(load, AGAIN_MS);
    window.addEventListener("focus", load);
    return () => {
      current = false;
      clearInterval(interval);
      window.removeEventListener("focus", load);
    };
  }, [tracking]);

  return { data, error };
}
