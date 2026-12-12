import { useEffect, useState } from "react";

const now = () => Date.now() / 1000;

/** The current time in seconds, updated every 10 seconds while `active`. */
export function useNow(active: boolean): number {
  const [seconds, setSeconds] = useState(now);

  useEffect(() => {
    if (!active) return;
    setSeconds(now());
    const interval = setInterval(() => setSeconds(now()), 10_000);
    return () => clearInterval(interval);
  }, [active]);

  return seconds;
}
