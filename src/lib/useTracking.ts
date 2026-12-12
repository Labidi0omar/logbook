import { useEffect, useState } from "react";
import type { Tracking } from "../bindings/Tracking";
import { api } from "./api";

/** Null until loaded. The database banner already explains a failure. */
export function useTracking(): Tracking | null {
  const [tracking, setTracking] = useState<Tracking | null>(null);

  useEffect(() => {
    const load = () => {
      api.getTracking().then(setTracking, () => undefined);
    };
    // Listen first, so a change during the first load isn't missed.
    const listening = api.onTrackingChanged(load);
    listening.then(load, load);
    return () => {
      listening.then((stop) => stop(), () => undefined);
    };
  }, []);

  return tracking;
}
