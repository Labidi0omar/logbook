import type { Goal } from "../bindings/Goal";
import type { Project } from "../bindings/Project";
import type { Timer } from "../bindings/Timer";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { Figure, Figures } from "../components/Figures";
import { FrozenWork } from "../components/FrozenWork";
import { GoalProgress } from "../components/GoalProgress";
import { Heatmap } from "../components/Heatmap";
import { SessionButton } from "../components/SessionButton";
import { api } from "../lib/api";
import { count, daysLeft, duration } from "../lib/format";
import { projectStatus } from "../lib/projectStatus";
import { useHistory } from "../lib/useHistory";
import { useNow } from "../lib/useNow";
import styles from "./DashboardPage.module.css";

interface Props {
  tracking: Tracking | null;
  onOpenProject: (id: number) => void;
  onOpenProjects: () => void;
  onOpenInbox: () => void;
  onOpenGoals: () => void;
}

export function DashboardPage(props: Props) {
  const { tracking, onOpenProject, onOpenProjects, onOpenInbox, onOpenGoals } = props;
  const { data: goals, error: goalsError } = useHistory(api.getGoals, tracking);
  const { data: days, error } = useHistory(api.getHeatmap, tracking);
  const now = useNow(tracking?.timer != null);
  if (!tracking) return <h1>Dashboard</h1>;

  if (tracking.projects.length === 0) {
    return (
      <>
        <h1>Dashboard</h1>
        <p className={styles.empty}>Add a project and link its repo to start tracking.</p>
        <Button kind="primary" onClick={onOpenProjects}>
          Add a project
        </Button>
      </>
    );
  }

  const { timer } = tracking;
  const active = tracking.projects.filter(({ status }) => status === "active");
  const current = tracking.projects.find(({ id }) => id === timer?.project_id);

  return (
    <div className={styles.page}>
      <h1>Dashboard</h1>
      <Figures>
        <Figure label="Streak" value={count(tracking.streak, "day")} />
        <Figure label="Today" value={duration(tracking.today_seconds)} />
        <Figure label="Commits today" value={tracking.today_commits.toLocaleString()} />
        {timer && current && (
          <Figure label={`Working on ${current.name}`} value={duration(now - timer.start)} />
        )}
      </Figures>
      <FrozenWork projects={tracking.projects} onOpen={onOpenProject} />

      <section>
        <h2>Active projects</h2>
        {active.length === 0 && (
          <>
            <p className={styles.empty}>No project is active. Open one to activate it.</p>
            <Button onClick={onOpenProjects}>Open projects</Button>
          </>
        )}
        <div className={styles.cards}>
          {active.map((project) => (
            <ProjectCard
              key={project.id}
              project={project}
              timer={timer}
              onOpen={() => onOpenProject(project.id)}
            />
          ))}
        </div>
      </section>

      <section>
        <h2>Last 26 weeks</h2>
        {error !== null && (
          <p className={styles.error} role="alert">
            {error}
          </p>
        )}
        {days && <Heatmap days={days} projects={tracking.projects} />}
      </section>

      {(goalsError !== null || (goals && goals.length > 0)) && (
        <section>
          <h2>Goals</h2>
          {goalsError !== null && (
            <p className={styles.error} role="alert">
              {goalsError}
            </p>
          )}
          <ul className={styles.goals}>
            {goals?.map((goal) => (
              <li key={goal.id}>
                <GoalRow goal={goal} onOpen={onOpenGoals} />
              </li>
            ))}
          </ul>
        </section>
      )}

      {tracking.unsorted_items > 0 && (
        <section className={styles.inbox}>
          <h2>Inbox</h2>
          <Button onClick={onOpenInbox}>Sort {count(tracking.unsorted_items, "item")}</Button>
        </section>
      )}
    </div>
  );
}

function GoalRow({ goal, onOpen }: { goal: Goal; onOpen: () => void }) {
  const late = goal.items.filter((item) => item.overdue).length;
  return (
    <button type="button" className={styles.goal} onClick={onOpen}>
      <span className={styles.goalTitle}>{goal.title}</span>
      <GoalProgress items={goal.items} />
      <span className={styles.error}>{late > 0 && `${late.toLocaleString()} overdue`}</span>
      <span className={goal.overdue ? styles.error : styles.dim}>
        {goal.days_left === null ? "No deadline" : daysLeft(goal.days_left)}
      </span>
    </button>
  );
}

interface CardProps {
  project: Project;
  timer: Timer | null;
  onOpen: () => void;
}

function ProjectCard({ project, timer, onOpen }: CardProps) {
  const card = project.card;
  const leftOff = card && (card.text.next !== "" ? `Next: ${card.text.next}` : card.text.doing);
  return (
    <div className={styles.card}>
      <button type="button" className={styles.open} onClick={onOpen}>
        <span className={styles.cardName}>
          <span className={styles.dot} style={{ background: project.color }} />
          <span>{project.name}</span>
        </span>
        <span className={styles.leftOff}>
          {card?.note || leftOff || project.last_commit_title}
        </span>
        <span className={styles.dim}>{projectStatus(project)}</span>
      </button>
      <div className={styles.cardFoot}>
        <span>{duration(project.week_seconds)} this week</span>
        <SessionButton projectId={project.id} projectName={project.name} timer={timer} />
      </div>
    </div>
  );
}
