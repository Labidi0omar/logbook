import { CalendarBlankIcon } from "@phosphor-icons/react/dist/csr/CalendarBlank";
import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import { CaretRightIcon } from "@phosphor-icons/react/dist/csr/CaretRight";
import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import {
  addDays,
  addMonths,
  deadlineName,
  fullDayName,
  longMonthName,
  today,
  weekdayName,
  weekFrom,
  weekStart,
} from "../lib/format";
import { Button } from "./Button";
import styles from "./DateField.module.css";

interface Props {
  label: string;
  /** YYYY-MM-DD */
  value: string | null;
  /** Gets an empty text when the date was removed. */
  onSave: (value: string) => void;
}

const STEPS: Record<string, (day: string) => string> = {
  ArrowLeft: (day) => addDays(day, -1),
  ArrowRight: (day) => addDays(day, 1),
  ArrowUp: (day) => addDays(day, -7),
  ArrowDown: (day) => addDays(day, 7),
  PageUp: (day) => addMonths(day, -1),
  PageDown: (day) => addMonths(day, 1),
};

/** A date with its calendar. Arrow keys move by day, Page Up and Page Down by month. */
export function DateField({ label, value, onSave }: Props) {
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [day, setDay] = useState(value ?? today());
  // The month buttons must keep the focus they have.
  const follow = useRef(false);

  useLayoutEffect(() => {
    if (!open || !panel.current || !button.current) return;
    const above =
      panel.current.getBoundingClientRect().top < button.current.getBoundingClientRect().top;
    panel.current.toggleAttribute("data-above", above);
  }, [open]);

  useEffect(() => {
    if (!open || !follow.current) return;
    follow.current = false;
    grid.current?.querySelector<HTMLElement>('[tabindex="0"]')?.focus();
  }, [open, day]);

  const close = (next?: string) => {
    panel.current?.hidePopover();
    if (next !== undefined && next !== (value ?? "")) onSave(next);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const step = STEPS[event.key];
    if (!step) return;
    event.preventDefault();
    follow.current = true;
    setDay(step(day));
  };

  const month = day.slice(0, 7);
  const first = weekStart(`${month}-01`);
  const weeks = Array.from({ length: 6 }, (_, week) => weekFrom(addDays(first, week * 7))).filter(
    (days) => days.some((date) => date.startsWith(month)),
  );

  return (
    <>
      <button
        ref={button}
        type="button"
        className={styles.field}
        data-empty={value === null || undefined}
        aria-label={`${label}: ${value === null ? "none" : fullDayName(value)}`}
        popoverTarget={id}
      >
        <CalendarBlankIcon size={16} aria-hidden />
        {value === null ? "Add a date" : deadlineName(value)}
      </button>
      <div
        ref={panel}
        id={id}
        popover="auto"
        role="dialog"
        aria-label={label}
        className={styles.calendar}
        onToggle={(event) => {
          const opened = event.newState === "open";
          if (opened) {
            follow.current = true;
            setDay(value ?? today());
          }
          setOpen(opened);
        }}
      >
        {open && (
          <>
            <header>
              <strong aria-live="polite">{longMonthName(day)}</strong>
              <button
                type="button"
                aria-label="Month before"
                onClick={() => setDay(addMonths(day, -1))}
              >
                <CaretLeftIcon size={16} aria-hidden />
              </button>
              <button
                type="button"
                aria-label="Month after"
                onClick={() => setDay(addMonths(day, 1))}
              >
                <CaretRightIcon size={16} aria-hidden />
              </button>
            </header>
            <div className={styles.week} aria-hidden="true">
              {weekFrom(first).map((date) => (
                <span key={date}>{weekdayName(date).slice(0, 2)}</span>
              ))}
            </div>
            <div ref={grid} onKeyDown={onKeyDown}>
              {weeks.map((days) => (
                <div key={days[0]} className={styles.week}>
                  {days.map((date) => (
                    <button
                      key={date}
                      type="button"
                      tabIndex={date === day ? 0 : -1}
                      aria-label={fullDayName(date)}
                      aria-pressed={date === value}
                      aria-current={date === today() ? "date" : undefined}
                      data-outside={!date.startsWith(month) || undefined}
                      onClick={() => close(date)}
                    >
                      {Number(date.slice(8))}
                    </button>
                  ))}
                </div>
              ))}
            </div>
            {value !== null && (
              <Button kind="quiet" onClick={() => close("")}>
                Remove the date
              </Button>
            )}
          </>
        )}
      </div>
    </>
  );
}
