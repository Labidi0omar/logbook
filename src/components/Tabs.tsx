import { travel } from "../lib/travel";
import { useMarker } from "../lib/useMarker";
import styles from "./Tabs.module.css";

interface Props<T extends string> {
  /** The title of each tab, in order. */
  tabs: Record<T, string>;
  current: T;
  onSelect: (tab: T) => void;
  /** The id of the element that shows the current tab. */
  panel: string;
}

export function Tabs<T extends string>({ tabs, current, onSelect, panel }: Props<T>) {
  const ids = Object.keys(tabs) as T[];
  const box = useMarker<HTMLDivElement>('[aria-selected="true"]');
  return (
    <div
      ref={box}
      className={styles.tabs}
      role="tablist"
      onKeyDown={(event) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
        const next = step && ids[ids.indexOf(current) + step];
        if (!next) return;
        onSelect(next);
        event.currentTarget.querySelectorAll("button")[ids.indexOf(next)]?.focus();
      }}
    >
      {ids.map((id) => (
        <button
          key={id}
          type="button"
          role="tab"
          aria-selected={id === current}
          aria-controls={panel}
          tabIndex={id === current ? 0 : -1}
          onClick={() => {
            if (id === current) return;
            const onward = ids.indexOf(id) > ids.indexOf(current);
            travel(onward ? "right" : "left", `#${panel}`, () => onSelect(id));
          }}
        >
          {tabs[id]}
        </button>
      ))}
    </div>
  );
}
