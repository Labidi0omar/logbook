import { useState, type KeyboardEvent } from "react";
import { api, errorMessage } from "../lib/api";
import { Button } from "./Button";
import { Row } from "./Field";
import styles from "./HotkeyField.module.css";

interface Props {
  label: string;
  hint: string;
  /** Like "Ctrl+Shift+L". Empty: off. */
  value: string;
  /** Why the stored keys don't work. */
  problem: string | null;
  onSave: (value: string) => Promise<void>;
}

export function HotkeyField({ label, hint, value, problem, onSave }: Props) {
  const [listening, setListening] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const fail = (failure: unknown) => setError(errorMessage(failure));
  const start = () => {
    setError(null);
    setListening(true);
    // Otherwise pressing the current keys would hide the window.
    api.pauseHotkeys(true).catch(fail);
  };
  const stop = () => {
    setListening(false);
    api.pauseHotkeys(false).catch(fail);
  };
  const save = (keys: string) => {
    onSave(keys).then(() => setError(null), fail).finally(stop);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (!listening) return;
    event.preventDefault();
    if (event.key === "Escape") stop();
    else if (!["Control", "Shift", "Alt", "AltGraph", "Meta"].includes(event.key)) {
      setListening(false);
      save(keysOf(event));
    }
  };

  return (
    <Row label={label} hint={hint} error={error ?? problem}>
      {(control) => (
        <div className={styles.keys}>
          <Button
            {...control}
            onClick={() => {
              if (!listening) start();
            }}
            onKeyDown={onKeyDown}
            onBlur={() => {
              if (listening) stop();
            }}
          >
            {listening ? "Press the new keys…" : value || "Off"}
          </Button>
          {value !== "" && !listening && (
            <Button kind="quiet" aria-label={`Turn off: ${label}`} onClick={() => save("")}>
              Turn off
            </Button>
          )}
        </div>
      )}
    </Row>
  );
}

function keysOf(event: KeyboardEvent): string {
  const keys = [
    event.ctrlKey && "Ctrl",
    event.altKey && "Alt",
    event.shiftKey && "Shift",
    event.metaKey && "Super",
    // A letter is where this keyboard has it. Shift changes other keys, so for
    // those the position is used.
    /^[a-z]$/i.test(event.key) ? event.key.toUpperCase() : event.code.replace(/^(Digit|Key)/, ""),
  ];
  return keys.filter(Boolean).join("+");
}
