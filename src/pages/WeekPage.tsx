import type { Day } from "../bindings/Day";
import type { Project } from "../bindings/Project";
import type { ProjectShare } from "../bindings/ProjectShare";
import type { Tracking } from "../bindings/Tracking";
import { Figure, Figures } from "../components/Figures";
import { Heatmap } from "../components/Heatmap";
import { api } from "../lib/api";
import { count, duration, fullWeekdayName, weekdayName, weekFrom } from "../lib/format";
import { useHistory } from "../lib/useHistory";
import styles from "./WeekPage.module.css";

export function WeekPage({ tracking }: { tracking: Tracking | null }) {
  const { data: week, error } = useHistory(api.getWeek, tracking);
  const { data: half } = useHistory(api.getHeatmap, tracking);
  if (!tracking || !week) {
    return (
      <>
        <h1>This week</h1>
        {error !== null && (
          <p className={styles.error} role="alert">
            {error}
          </p>
        )}
      </>
    );
  }

  const { total, before, days, projects } = week;
  const today = days.at(-1);
  const shared = projects.reduce((sum, { seconds }) => sum + seconds, 0) > total.seconds;

  return (
    <div className={styles.page}>
      <h1>This week</h1>
      <div className={styles.sheet}>
        <section>
          <Figures>
            <Figure label="Work time" value={duration(total.seconds)}>
              <Change now={total.seconds} before={before.seconds} format={duration} />
            </Figure>
            <Figure label="Commits" value={total.commits.toLocaleString()}>
              <Change
                now={total.commits}
                before={before.commits}
                format={(n) => n.toLocaleString()}
              />
            </Figure>
            <Figure label="Stuck" value={count(total.stuck, "time")}>
              <Change now={total.stuck} before={before.stuck} format={(n) => n.toLocaleString()} />
            </Figure>
          </Figures>
          {today && (
            <p className={styles.note}>
              The arrows compare with last week, Monday to {fullWeekdayName(today.date)}.
            </p>
          )}
        </section>

        <section>
          <h2>Time per project</h2>
          {projects.length === 0 ? (
            <p className={styles.dim}>No work yet this week. Your next commit shows up here.</p>
          ) : (
            <TimePerProject shares={projects} projects={tracking.projects} />
          )}
          {shared && (
            <p className={styles.note}>
              Time spent on two projects at once counts for both, but once in the total
            </p>
          )}
        </section>

        <section>
          <h2>Commits per day</h2>
          <CommitsPerDay days={days} />
        </section>

        {half && (
          <section>
            <h2>
              Last 26 weeks
              {tracking.streak > 1 && (
                <span className={styles.streak}>{count(tracking.streak, "day")} in a row</span>
              )}
            </h2>
            <Heatmap days={half} projects={tracking.projects} />
          </section>
        )}
      </div>
    </div>
  );
}

interface ChangeProps {
  now: number;
  before: number;
  format: (value: number) => string;
}

function Change({ now, before, format }: ChangeProps) {
  if (now === before) return "same as last week";
  const up = now > before;
  return (
    <>
      <span role="img" aria-label={up ? "Up" : "Down"}>
        {up ? "↑" : "↓"}
      </span>{" "}
      from {format(before)}
    </>
  );
}

function TimePerProject({ shares, projects }: { shares: ProjectShare[]; projects: Project[] }) {
  const most = Math.max(...shares.map(({ seconds }) => seconds), 1);
  return (
    <ul className={styles.bars}>
      {shares.map(({ project_id, seconds }) => {
        const project = projects.find(({ id }) => id === project_id);
        return (
          project && (
            <li key={project_id}>
              <span className={styles.name} title={project.name}>
                {project.name}
              </span>
              <span className={styles.track}>
                <span
                  className={styles.bar}
                  style={{ background: project.color, flexGrow: seconds / most }}
                />
                <span className={styles.value}>{duration(seconds)}</span>
                <span style={{ flexGrow: 1 - seconds / most }} />
              </span>
            </li>
          )
        );
      })}
    </ul>
  );
}

function CommitsPerDay({ days }: { days: Day[] }) {
  const most = Math.max(...days.map(({ commits }) => commits), 1);
  const monday = days[0]?.date;
  if (monday === undefined) return null;
  return (
    <ol className={styles.columns}>
      {weekFrom(monday).map((date, index) => {
        // Days that are still to come have no number, unlike a day with 0.
        const day = days[index];
        return (
          <li key={date} aria-current={index === days.length - 1 ? "date" : undefined}>
            <span className={styles.plot}>
              {day && <span>{day.commits.toLocaleString()}</span>}
              {day && day.commits > 0 && (
                <span
                  className={styles.column}
                  style={{ height: `${(day.commits / most) * 100}px` }}
                />
              )}
            </span>
            <span className={styles.weekday}>{weekdayName(date)}</span>
          </li>
        );
      })}
    </ol>
  );
}
