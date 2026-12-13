import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import type { Pebble } from "../bindings/Pebble";
import type { Project } from "../bindings/Project";
import { date, daysBetween, duration, shortDay, addDays } from "../lib/format";
import styles from "./TimeStrip.module.css";

const DAYS = { narrow: 28, wide: 60 };
const WIDE = 600;
/** The widest a stone is, and the least height it has, in pixels. */
const WIDTH = 13;
const LEAST = 5;
const GAP = 2;
/** Left free above the highest stack. */
const TOP = 12;
/** Days with less work than this don't fill the height. */
const FULL_SECONDS = 2 * 3600;

interface Props {
  /** Oldest first. */
  sessions: Pebble[];
  /** `YYYY-MM-DD` */
  today: string;
  projects: Map<number, Project>;
  currentId: number;
  /** The session that is running. */
  live: Pebble | null;
  chosen: Pebble | null;
  onChoose: (session: Pebble | null) => void;
  onOpen: (projectId: number) => void;
}

interface Stone {
  session: Pebble;
  left: number;
  bottom: number;
  height: number;
  /** Its turn when all of them first appear. */
  delay: number;
}

/** They build up once, when Logbook opens. */
let built = false;

/** Every session of the last weeks as a stone, one stack per day. */
export function TimeStrip(props: Props) {
  const { sessions, today, projects, currentId, live, chosen, onChoose, onOpen } = props;
  const box = useRef<HTMLDivElement>(null);
  const [{ width, height }, setSize] = useState({ width: 0, height: 0 });
  const [first] = useState(!built);
  useEffect(() => {
    built = true;
  }, []);

  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    const measure = () => setSize({ width: element.clientWidth, height: element.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const days = width > WIDE ? DAYS.wide : DAYS.narrow;
  const from = addDays(today, 1 - days);
  const all = live ? [...sessions, live] : sessions;
  const stoneWidth = Math.min(WIDTH, width / days - 3);
  const stones = width > 0 ? stack(all, from, days, width / days, stoneWidth, height) : [];

  const nearest = (x: number, y: number) => {
    let best: Pebble | null = null;
    let least = Infinity;
    for (const { session, left, bottom, height: high } of stones) {
      const away = Math.max(bottom - y, y - bottom - high, 0);
      const distance = Math.abs(left + stoneWidth / 2 - x) * 3 + away;
      if (distance < least) [least, best] = [distance, session];
    }
    return best;
  };

  const onKeyDown = (event: KeyboardEvent) => {
    const at = stones.findIndex(({ session }) => isSame(session, chosen));
    if (event.key === "Escape") onChoose(null);
    else if (event.key === "ArrowLeft") {
      onChoose(stones[at === -1 ? stones.length - 1 : Math.max(0, at - 1)]?.session ?? null);
    } else if (event.key === "ArrowRight") {
      if (at !== -1) onChoose(stones[at + 1]?.session ?? null);
    } else if (event.key === "Enter" && chosen) onOpen(chosen.project_id);
    else return;
    event.preventDefault();
  };

  const at = chosen ? stones.findIndex(({ session }) => isSame(session, chosen)) : stones.length;
  return (
    <div className={styles.time}>
      <div
        ref={box}
        className={styles.strip}
        data-first={first || undefined}
        data-choosing={chosen !== null || undefined}
        role="slider"
        tabIndex={0}
        aria-label="Your sessions. Use the arrow keys to go back in time, and Enter to open the project."
        aria-valuemin={0}
        aria-valuemax={stones.length}
        aria-valuenow={Math.max(0, at)}
        aria-valuetext={chosen ? describe(chosen, projects) : "Now"}
        onPointerMove={(event) => {
          const area = event.currentTarget.getBoundingClientRect();
          onChoose(nearest(event.clientX - area.left, area.bottom - event.clientY));
        }}
        onPointerLeave={() => onChoose(null)}
        onBlur={() => onChoose(null)}
        onKeyDown={onKeyDown}
        onClick={() => chosen && onOpen(chosen.project_id)}
      >
        {stones.map(({ session, left, bottom, height: high, delay }) => (
          <span
            key={`${session.project_id} ${session.start}`}
            className={styles.stone}
            data-mine={session.project_id === currentId || undefined}
            data-chosen={isSame(session, chosen) || undefined}
            data-live={session === live || undefined}
            style={{
              left,
              bottom,
              width: stoneWidth,
              height: high,
              borderRadius: Math.min(5, high / 2),
              animationDelay: first ? `${delay}ms` : undefined,
              color: projects.get(session.project_id)?.color,
            }}
          />
        ))}
        {stones.length === 0 && width > 0 && <p>Your sessions stack up here, one stone for each</p>}
      </div>
      <div className={styles.axis} aria-hidden="true">
        <span>{shortDay(from)}</span>
        <span>Today</span>
      </div>
    </div>
  );
}

/** The sessions load again now and then, so the same one can be another object. */
const isSame = (a: Pebble, b: Pebble | null) =>
  a.project_id === b?.project_id && a.start === b.start;

function stack(
  sessions: Pebble[],
  from: string,
  days: number,
  column: number,
  width: number,
  height: number,
): Stone[] {
  const byDay = new Map<number, Pebble[]>();
  for (const session of sessions) {
    const day = daysBetween(from, session.day);
    if (day < 0 || day >= days) continue;
    const found = byDay.get(day);
    if (found) found.push(session);
    else byDay.set(day, [session]);
  }
  const total = (day: Pebble[]) => day.reduce((sum, { start, end }) => sum + end - start, 0);
  const most = Math.max(FULL_SECONDS, ...[...byDay.values()].map(total));
  const stacks = [...byDay].sort(([a], [b]) => a - b);

  // Short sessions are drawn higher than they are, so a full day can need more
  // than its share.
  const place = (scale: number) =>
    stacks.flatMap(([day, its]) => {
      let bottom = 0;
      return its.map((session, index): Stone => {
        const high = Math.max(LEAST, (session.end - session.start) * scale);
        const stone = {
          session,
          left: day * column + (column - width) / 2,
          bottom,
          height: high,
          delay: day * 9 + index * 25,
        };
        bottom += high + GAP;
        return stone;
      });
    });
  const room = height - TOP;
  const stones = place(room / most);
  const highest = Math.max(1, ...stones.map(({ bottom, height: high }) => bottom + high));
  if (highest <= room) return stones;
  return stones.map((stone) => ({
    ...stone,
    bottom: (stone.bottom * room) / highest,
    height: (stone.height * room) / highest,
  }));
}

function describe(session: Pebble, projects: Map<number, Project>): string {
  const name = projects.get(session.project_id)?.name ?? "";
  return `${name}, ${date(session.start)}, ${duration(session.end - session.start)}: ${session.title}`;
}
