import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import styles from "./CommandPalette.module.css";

export interface Command {
  label: string;
  /** A project's color. */
  color?: string;
  run: () => void;
}

interface Props {
  commands: Command[];
  /** Offered last, for text that isn't a command. */
  onSearch: (query: string) => void;
  onClose: () => void;
}

/** "im" and "i'm" both find "I’m stuck". */
const plain = (text: string) => text.toLowerCase().replace(/['’]/g, "");

/** Render it only while it is open. */
export function CommandPalette({ commands, onSearch, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const chosen = useRef<HTMLLIElement>(null);
  const [text, setText] = useState("");
  const [index, setIndex] = useState(0);
  const id = useId();

  useEffect(() => dialog.current?.showModal(), []);
  useEffect(() => {
    // In braces: newer browsers return a promise here, and React would call it.
    chosen.current?.scrollIntoView({ block: "nearest" });
  }, [index]);

  const words = plain(text).split(/\s+/).filter(Boolean);
  const shown = commands.filter(({ label }) => {
    const name = plain(label);
    return words.every((word) => name.includes(word));
  });
  const query = text.trim();
  if (query !== "") shown.push({ label: `Search for “${query}”`, run: () => onSearch(query) });
  // The list can get shorter by itself, for example when a project is frozen.
  const current = Math.min(index, shown.length - 1);

  const run = (command: Command | undefined) => {
    if (!command) return;
    // Closed first, so that the command can open a panel of its own.
    dialog.current?.close();
    command.run();
  };

  const onKeyDown = (event: KeyboardEvent) => {
    // Enter can also finish a word in a Japanese or Chinese keyboard.
    if (event.nativeEvent.isComposing) return;
    const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1 };
    const step = steps[event.key];
    if (step !== undefined) {
      event.preventDefault();
      setIndex((current + step + shown.length) % shown.length);
    } else if (event.key === "Enter") {
      event.preventDefault();
      run(shown[current]);
    }
  };

  return (
    <dialog
      ref={dialog}
      className={styles.dialog}
      aria-label="Commands"
      onClose={onClose}
      onClick={(event) => {
        // The dialog itself is only hit outside of its content.
        if (event.target === dialog.current) dialog.current.close();
      }}
    >
      <div className={styles.content}>
        <input
          role="combobox"
          aria-label="Command"
          aria-expanded="true"
          aria-controls={id}
          aria-activedescendant={`${id}-${current}`}
          autoComplete="off"
          spellCheck={false}
          placeholder="Type a project or a command"
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            setIndex(0);
          }}
          onKeyDown={onKeyDown}
        />
        <ul id={id} role="listbox" aria-label="Commands">
          {shown.map((command, position) => (
            <li
              key={`${position} ${command.label}`}
              ref={position === current ? chosen : undefined}
              id={`${id}-${position}`}
              role="option"
              aria-selected={position === current}
              onMouseMove={() => setIndex(position)}
              onClick={() => run(command)}
            >
              <span className={styles.dot} style={{ background: command.color }} />
              <span className={styles.label} title={command.label}>
                {command.label}
              </span>
            </li>
          ))}
        </ul>
      </div>
    </dialog>
  );
}
