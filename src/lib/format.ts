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
const TIME = new Intl.DateTimeFormat(undefined, {
  hour: "2-digit",
  minute: "2-digit",
});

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

const LONG_MONTH = new Intl.DateTimeFormat(undefined, {
  month: "long",
  year: "numeric",
});
const FULL_DAY = new Intl.DateTimeFormat(undefined, { dateStyle: "full" });

export const longMonthName = (day: string) => LONG_MONTH.format(asDate(day));
export const fullDayName = (day: string) => FULL_DAY.format(asDate(day));

/** Names the year only when it isn't this one. */
export function deadlineName(day: string): string {
  const named = day.slice(0, 4) === today().slice(0, 4) ? DATE : DATE_WITH_YEAR;
  return named.format(asDate(day));
}

function asDay(at: Date): string {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
}

export const today = () => asDay(new Date());

export function addDays(day: string, amount: number): string {
  const at = asDate(day);
  at.setDate(at.getDate() + amount);
  return asDay(at);
}

/** The same day in another month, or that month's last day. */
export function addMonths(day: string, amount: number): string {
  const at = asDate(day);
  const wanted = at.getDate();
  at.setDate(1);
  at.setMonth(at.getMonth() + amount + 1, 0);
  at.setDate(Math.min(wanted, at.getDate()));
  return asDay(at);
}

/** The Monday of a day's week. */
export const weekStart = (day: string) => addDays(day, -((asDate(day).getDay() + 6) % 7));

/** The seven days starting at `monday`. */
export const weekFrom = (monday: string) =>
  Array.from({ length: 7 }, (_, index) => addDays(monday, index));

/** How many days lie between two days. */
export const daysBetween = (from: string, to: string) =>
  Math.round((asDate(to).getTime() - asDate(from).getTime()) / 86_400_000);

/** How long ago something was. `at` is in UTC seconds. */
export function since(at: number | null): string {
  if (at === null) return "";
  const days = daysBetween(asDay(new Date(at * 1000)), today());
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days < 14) return `${days} days ago`;
  if (days < 60) return `${Math.round(days / 7)} weeks ago`;
  return `${Math.round(days / 30)} months ago`;
}

const SHORT_DATE = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });

/** "Today", "Yesterday" or the date. `at` is in UTC seconds. */
export function recentDay(at: number): string {
  const day = new Date(at * 1000);
  const days = daysBetween(asDay(day), today());
  return days === 0 ? "Today" : days === 1 ? "Yesterday" : SHORT_DATE.format(day);
}
export const shortDay = (day: string) => SHORT_DATE.format(asDate(day));
