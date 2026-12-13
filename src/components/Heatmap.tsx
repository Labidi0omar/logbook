import { useState, type CSSProperties, type KeyboardEvent } from "react";
import type { Day } from "../bindings/Day";
import type { Project } from "../bindings/Project";
import { count, dayName, duration, monthName, weekdayName } from "../lib/format";
import styles from "./Heatmap.module.css";

/** Each shade starts at this many seconds of work. */
const SHADES = [
  { from: 0, label: "Under 1 h" },
  { from: 3600, label: "1 to 2 h" },
  { from: 2 * 3600, label: "2 to 4 h" },
  { from: 4 * 3600, label: "4 h or more" },
];

function shade(day: Day): number {
  // A lone commit can have no time when the lead-in is set to 0.
  if (day.seconds === 0 && day.commits === 0) return 0;
  return SHADES.filter(({ from }) => day.seconds >= from).length;
}

/** `days` starts on a Monday and ends today. One column per week. */
export function Heatmap({ days, projects }: { days: Day[]; projects: Project[] }) {
  const [active, setActive] = useState<number | null>(null);
  // Tab reaches one day, and the arrow keys move from there.
  const [chosen, setChosen] = useState<number | null>(null);
  const last = days.length - 1;
  const cursor = Math.min(chosen ?? last, last);
  const weeks = Math.ceil(days.length / 7);

  const move = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") setActive(null);
    const step = { ArrowLeft: -7, ArrowRight: 7, ArrowUp: -1, ArrowDown: 1 }[event.key];
    const next = { Home: 0, End: last }[event.key] ?? (step === undefined ? -1 : cursor + step);
    if (step !== undefined || event.key === "Home" || event.key === "End") event.preventDefault();
    if (next < 0 || next > last) return;
    setChosen(next);
    event.currentTarget.querySelector<HTMLElement>(`[data-day="${next}"]`)?.focus();
  };

  return (
    <>
      <div
        className={styles.grid}
        style={{ "--weeks": weeks } as CSSProperties}
        role="group"
        aria-label="Work per day. Use the arrow keys to move between days."
        onKeyDown={move}
        onMouseLeave={() => setActive(null)}
      >
        {[0, 2, 4].map((row) => {
          const day = days[row];
          return (
            day && (
              <span key={row} className={styles.weekday} style={{ gridRow: row + 2 }} aria-hidden>
                {weekdayName(day.date)}
              </span>
            )
          );
        })}
        {monthLabels(days).map(({ week, name }) => (
          <span key={week} className={styles.month} style={{ gridColumn: week + 2 }} aria-hidden>
            {name}
          </span>
        ))}
        {days.map((day, index) => {
          const week = Math.floor(index / 7);
          return (
            <div
              key={day.date}
              className={styles.day}
              style={{ gridColumn: week + 2, gridRow: (index % 7) + 2 }}
              data-day={index}
              data-shade={shade(day)}
              role="img"
              aria-label={describe(day, projects)}
              tabIndex={index === cursor ? 0 : -1}
              onMouseEnter={() => setActive(index)}
              onFocus={() => {
                setChosen(index);
                setActive(index);
              }}
              onBlur={() => setActive(null)}
            >
              {index === active && (
                <Breakdown day={day} projects={projects} onLeft={week >= weeks / 2} />
              )}
            </div>
          );
        })}
      </div>
      <ul className={styles.legend} aria-label="Shades">
        {SHADES.map(({ label }, index) => (
          <li key={label}>
            <span className={styles.swatch} data-shade={index + 1} />
            {label}
          </li>
        ))}
      </ul>
    </>
  );
}

interface BreakdownProps {
  day: Day;
  projects: Project[];
  onLeft: boolean;
}

function Breakdown({ day, projects, onLeft }: BreakdownProps) {
  return (
    <div className={styles.tip} data-left={onLeft}>
      <div className={styles.tipDate}>{dayName(day.date)}</div>
      {day.commits === 0 && day.seconds === 0 ? (
        "No work"
      ) : (
        <>
          <strong>{duration(day.seconds)}</strong>, {count(day.commits, "commit")}
          <ul>
            {named(day, projects).map(({ project, seconds }) => (
              <li key={project.id}>
                <span className={styles.key} style={{ background: project.color }} />
                <span className={styles.tipName}>{project.name}</span>
                <span>{duration(seconds)}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

function describe(day: Day, projects: Project[]): string {
  if (day.commits === 0 && day.seconds === 0) return `${dayName(day.date)}: no work`;
  const parts = named(day, projects).map(
    ({ project, seconds }) => `${project.name} ${duration(seconds)}`,
  );
  return `${dayName(day.date)}: ${duration(day.seconds)}, ${count(day.commits, "commit")}. ${parts.join(", ")}`;
}

/** Skips a project deleted a moment ago: the days are about to load again. */
function named(day: Day, projects: Project[]) {
  return day.projects.flatMap(({ project_id, seconds }) => {
    const project = projects.find(({ id }) => id === project_id);
    return project ? [{ project, seconds }] : [];
  });
}

/** One label above the first week that starts in each month. */
function monthLabels(days: Day[]): { week: number; name: string }[] {
  const mondays = days.filter((_, index) => index % 7 === 0);
  const labels = mondays.flatMap((monday, week) => {
    const before = mondays[week - 1];
    const starts = !before || before.date.slice(0, 7) !== monday.date.slice(0, 7);
    return starts ? [{ week, name: monthName(monday.date) }] : [];
  });
  // A month with only one column left has no room for its name.
  return labels.filter(({ week }, index) => (labels[index + 1]?.week ?? Infinity) - week > 1);
}
