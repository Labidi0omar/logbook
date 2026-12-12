export function duration(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  const hours = Math.floor(minutes / 60);
  if (hours === 0) return `${minutes} min`;
  return `${hours} h ${String(minutes % 60).padStart(2, "0")}`;
}

export function count(amount: number, noun: string, plural = `${noun}s`): string {
  return `${amount.toLocaleString()} ${amount === 1 ? noun : plural}`;
}

/** How far away a day is. Negative: it has passed. */
export function daysLeft(days: number): string {
  if (days === 0) return "Due today";
  return days > 0 ? `${count(days, "day")} left` : `${count(-days, "day")} late`;
}

const DATE = new Intl.DateTimeFormat(undefined, {
  weekday: "short",
  day: "numeric",
  month: "short",
});
const DATE_WITH_YEAR = new Intl.DateTimeFormat(undefined, {
  day: "numeric",
  month: "short",
  year: "numeric",
});
const TIME = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });

/** `at` is in UTC seconds, shown in local time. */
export function date(at: number): string {
  const day = new Date(at * 1000);
  const thisYear = day.getFullYear() === new Date().getFullYear();
  return (thisYear ? DATE : DATE_WITH_YEAR).format(day);
}

export function time(at: number): string {
  return TIME.format(new Date(at * 1000));
}

// Calendar days come from Rust as YYYY-MM-DD, already in local time. Noon keeps
// them on the right day through a clock change.
const asDate = (day: string) => new Date(`${day}T12:00`);

const MONTH = new Intl.DateTimeFormat(undefined, { month: "short" });
const WEEKDAY = new Intl.DateTimeFormat(undefined, { weekday: "short" });
const FULL_WEEKDAY = new Intl.DateTimeFormat(undefined, { weekday: "long" });

export const dayName = (day: string) => DATE.format(asDate(day));
export const monthName = (day: string) => MONTH.format(asDate(day));
export const weekdayName = (day: string) => WEEKDAY.format(asDate(day));
export const fullWeekdayName = (day: string) => FULL_WEEKDAY.format(asDate(day));

/** The seven days starting at `monday`. */
export function weekFrom(monday: string): string[] {
  return Array.from({ length: 7 }, (_, index) => {
    const day = asDate(monday);
    day.setDate(day.getDate() + index);
    const pad = (value: number) => String(value).padStart(2, "0");
    return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
  });
}
