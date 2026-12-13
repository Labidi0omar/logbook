import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import { CheckIcon } from "@phosphor-icons/react/dist/csr/Check";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import type { Activity } from "../bindings/Activity";
import type { Home } from "../bindings/Home";
import type { Pebble } from "../bindings/Pebble";
import type { Place } from "../bindings/Place";
import type { Project } from "../bindings/Project";
import type { Story } from "../bindings/Story";
import type { Timer } from "../bindings/Timer";
import type { Tracking } from "../bindings/Tracking";
import type { WorkState } from "../bindings/WorkState";
import { ActivateButton } from "../components/ActivateButton";
import { Button } from "../components/Button";
import { Tabs } from "../components/Tabs";
import { TimeStrip } from "../components/TimeStrip";
import { api, errorMessage } from "../lib/api";
import { count, date, duration, recentDay, since } from "../lib/format";
import { sessionTitle } from "../lib/sessionTitle";
import type { Notice } from "../lib/useAdding";
import { useHistory } from "../lib/useHistory";
import { useNow } from "../lib/useNow";
import { ProjectDetails } from "./ProjectDetails";
import { ProjectFeatures } from "./ProjectFeatures";
import { ProjectHistory } from "./ProjectHistory";
import { ProjectPlan } from "./ProjectPlan";
import { ProjectScreenshots } from "./ProjectScreenshots";
import styles from "./HomePage.module.css";

const TABS = {
  now: "Now",
  plan: "Plan",
  history: "History",
  features: "Features",
  screenshots: "Screenshots",
  details: "Details",
};
export type ProjectTab = keyof typeof TABS;

const STATES: Record<WorkState, string> = {
  works: "Works",
  untested: "Not tested",
  unfinished: "Unfinished",
  broken: "Broken",
};

const EASE_OUT = "cubic-bezier(0.23, 1, 0.32, 1)";
const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

interface Props {
  project: Project;
  /** The latest one first. */
  projects: Project[];
  tracking: Tracking;
  home: Home;
  tab: ProjectTab;
  onTab: (tab: ProjectTab) => void;
  /** To the list of projects, when it was opened from there. */
  onBack: (() => void) | undefined;
  onProject: (id: number) => void;
  onStuck: () => void;
  onCommits: () => void;
  onNotice: (notice: Notice) => void;
}

/** One project: what comes next, and everything that came before. */
export function HomePage(props: Props) {
  const { project, tracking, tab, onTab, onBack, onStuck, onCommits } = props;
  const loadStory = useCallback(() => api.getStory(project.id), [project.id]);
  const loadActivity = useCallback(() => api.getActivity(project.id), [project.id]);
  const { data: story, error: storyError } = useHistory<Story>(loadStory, tracking);
  const { data: activity, error: activityError } = useHistory<Activity>(loadActivity, tracking);
  const error = storyError ?? activityError;

  return (
    <div className={styles.page}>
      <header className={styles.head}>
        {onBack && (
          <button type="button" className={styles.back} aria-label="All projects" onClick={onBack}>
            <CaretLeftIcon size={18} aria-hidden />
          </button>
        )}
        <h1 title={project.name}>
          <span className={styles.dot} style={{ background: project.color }} />
          <span className={styles.name} data-project-name={project.id}>
            {project.name}
          </span>
        </h1>
        <Tabs tabs={TABS} current={tab} onSelect={onTab} panel="project-tab" />
      </header>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      <div id="project-tab" role="tabpanel" aria-label={TABS[tab]}>
        {tab === "now" && <Now {...props} story={story} onStuck={onStuck} />}
        {tab === "plan" && (
          <ProjectPlan key={project.id} projectId={project.id} tracking={tracking} />
        )}
        {tab === "history" && story && (
          <ProjectHistory key={project.id} project={project} story={story} />
        )}
        {tab === "features" && story && (
          <ProjectFeatures key={project.id} projectId={project.id} features={story.features} />
        )}
        {tab === "screenshots" && story && activity && (
          <ProjectScreenshots items={activity.items} story={story} />
        )}
        {tab === "details" && (
          <ProjectDetails
            key={project.id}
            project={project}
            tracking={tracking}
            activity={activity}
            onCommits={onCommits}
            onNotice={props.onNotice}
          />
        )}
      </div>
    </div>
  );
}

function Now(props: Props & { story: Story | null }) {
  const { project, projects, tracking, home, story, onTab, onProject } = props;
  const [chosen, setChosen] = useState<Pebble | null>(null);
  const { timer } = tracking;
  const now = useNow(timer !== null);
  const byId = new Map(projects.map((known) => [known.id, known]));
  const place = home.projects.find(({ project_id: id }) => id === project.id);
  const live = timer && running(timer, home.today, now);
  // Until it is stopped, the one that is counted is drawn as the live one.
  const past = home.sessions.filter(
    ({ project_id: id, start }) => !(id === timer?.project_id && start === timer.start),
  );
  const focus = useRef<HTMLDivElement>(null);

  useSwitch(project.id, focus);

  return (
    <>
      <section
        className={styles.focus}
        data-choosing={chosen !== null || undefined}
        aria-label="What comes next"
      >
        <div ref={focus} className={styles.now}>
          {place && <Focus key={project.id} {...props} place={place} now={now} />}
        </div>
        <div className={styles.past} aria-live="polite">
          {chosen && <Past session={chosen} project={byId.get(chosen.project_id)} />}
        </div>
      </section>
      <section className={styles.time} aria-label="Your time">
        <TimeStrip
          sessions={past}
          today={home.today}
          projects={byId}
          currentId={project.id}
          live={live}
          chosen={chosen}
          onChoose={setChosen}
          onOpen={onProject}
        />
      </section>
      {story && <Recent story={story} onOpen={() => onTab("history")} />}
      <Others {...props} working={timer !== null} />
    </>
  );
}

function running(timer: Timer, today: string, now: number): Pebble {
  return {
    project_id: timer.project_id,
    day: today,
    start: timer.start,
    end: Math.max(timer.start, now),
    commits: 0,
    title: "Working on it now",
    did: "",
  };
}

/** What comes next fades up when another project is opened. */
function useSwitch(projectId: number, focus: RefObject<HTMLDivElement | null>) {
  const before = useRef(projectId);
  useLayoutEffect(() => {
    if (before.current === projectId) return;
    before.current = projectId;
    if (still()) return;
    focus.current?.animate([{ opacity: 0, transform: "translateY(10px)" }, {}], {
      duration: 280,
      easing: EASE_OUT,
    });
  }, [projectId, focus]);
}

interface FocusProps extends Props {
  place: Place;
  now: number;
}

function Focus({ project, tracking, place, now, onStuck, onNotice }: FocusProps) {
  const { step } = place;
  const { timer } = tracking;
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const line = useRef<HTMLParagraphElement>(null);
  const leaving = useRef<Animation | null>(null);
  const working = timer?.project_id === project.id;

  // The step that was done went up. The next one follows it.
  const shown = useRef(step?.card_id);
  useLayoutEffect(() => {
    if (shown.current === step?.card_id) return;
    shown.current = step?.card_id;
    leaving.current?.cancel();
    leaving.current = null;
    if (still()) return;
    line.current?.animate([{ opacity: 0, transform: "translateY(14px)" }, {}], {
      duration: 360,
      easing: EASE_OUT,
    });
  }, [step?.card_id]);

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    }
    setBusy(false);
  };

  const finish = (cardId: number) =>
    run(async () => {
      if (line.current && !still()) {
        leaving.current = line.current.animate(
          [{}, { opacity: 0, transform: "translateY(-10px)" }],
          { duration: 240, easing: EASE_OUT, fill: "forwards" },
        );
        await leaving.current.finished;
      }
      try {
        await api.finishStep(cardId, true);
      } catch (failure) {
        leaving.current?.cancel();
        throw failure;
      }
      onNotice({
        text: "Done",
        failed: false,
        undo: () => void run(() => api.finishStep(cardId, false)),
      });
    });

  const toggle = () =>
    run(async () => {
      if (working) {
        await api.stopSession();
        return;
      }
      await api.startSession(project.id);
      if (place.chat_id === null) return;
      await api.continueChat(place.chat_id);
      onNotice({ text: "Your last chat opens in Claude", failed: false });
    });

  const text = step?.text.replace(/\.$/, "") ?? "Nothing is waiting here";
  return (
    <>
      <span className={styles.label}>{step ? "Next" : "Up to date"}</span>
      <p ref={line} className={styles.step} data-long={text.length > 78 || undefined} title={text}>
        {text}
      </p>
      <div className={styles.actions}>
        {project.status === "active" ? (
          <button
            type="button"
            className={styles.main}
            data-working={working || undefined}
            disabled={busy}
            title={
              working || place.chat_id === null
                ? undefined
                : "Starts the clock and opens your last chat in Claude"
            }
            onClick={() => void toggle()}
          >
            <span aria-hidden={working}>{place.chat_id === null ? "Start" : "Continue"}</span>
            <span aria-hidden={!working}>Stop {working && duration(now - timer.start)}</span>
          </button>
        ) : (
          <ActivateButton
            project={project}
            tracking={tracking}
            run={(action) => void run(() => action)}
          />
        )}
        {step && (
          <Button
            kind="quiet"
            className={styles.action}
            disabled={busy}
            onClick={() => void finish(step.card_id)}
          >
            <CheckIcon size={19} aria-hidden />
            Done
          </Button>
        )}
        {project.status !== "done" && (
          <Button kind="quiet" className={styles.action} onClick={onStuck}>
            I’m stuck
          </Button>
        )}
      </div>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </>
  );
}

/** The session that is pointed at. */
function Past({ session, project }: { session: Pebble; project: Project | undefined }) {
  const { commits, title, did } = session;
  return (
    <>
      <p className={styles.label}>
        <strong>
          <span className={styles.dot} style={{ background: project?.color }} />
          {project?.name}
        </strong>
        {date(session.start)}, {duration(session.end - session.start)}
      </p>
      <p className={styles.step} data-past>
        {title || (commits > 0 ? count(commits, "commit") : "Worked with Claude")}
      </p>
      <p className={styles.did}>{did || (commits > 0 && count(commits, "commit"))}</p>
    </>
  );
}

const SHOWN = 8;

/** What was done last in this project. */
function Recent({ story, onOpen }: { story: Story; onOpen: () => void }) {
  const rows = story.sessions
    .flatMap((session) => {
      if (session.source === "me") return [];
      if (session.features.length === 0) {
        const name = { feature: sessionTitle(session), state: null };
        return [{ ...name, key: session.key, at: session.end }];
      }
      return session.features
        .map(({ id, feature, state, at }) => ({ key: String(id), feature, state, at }))
        .reverse();
    })
    // Only how a feature stands now.
    .filter((row, index, all) => all.findIndex(({ feature }) => feature === row.feature) === index)
    .slice(0, SHOWN)
    .map((row) => ({ ...row, day: recentDay(row.at) }));
  if (rows.length === 0) return null;
  return (
    <section className={styles.recent} aria-label="What you did last">
      <ul className={styles.rows}>
        {rows.map(({ key, feature, state, day }, index) => (
          <li key={key}>
            <button type="button" className={styles.entry} onClick={onOpen}>
              <span className={styles.quiet}>{day !== rows[index - 1]?.day && day}</span>
              <span className={styles.feature} title={feature}>
                {feature}
              </span>
              <span className={styles.quiet} data-state={state ?? undefined}>
                {state && STATES[state]}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The other projects, for a window without the sidebar. */
function Others({ project, projects, home, onProject, working }: Props & { working: boolean }) {
  const list = useRef<HTMLUListElement>(null);
  const tops = useRef(new Map<string, number>());
  const travel = useRef<DOMRect | null>(null);

  // The name moves from its row to the top, and the others close the gap.
  useEffect(() => {
    const from = travel.current;
    travel.current = null;
    if (!from || still()) return;
    const title = document.getElementById("top-title");
    const to = title?.getBoundingClientRect();
    if (title && to && to.height > 0) {
      const move = `translate(${from.left - to.left}px, ${from.top - to.top}px)`;
      title.animate([{ transform: move }, {}], {
        duration: 320,
        easing: "cubic-bezier(0.32, 0.72, 0, 1)",
      });
    }
    for (const row of list.current?.children ?? []) {
      const before = tops.current.get((row as HTMLElement).dataset.id ?? "");
      const by = before === undefined ? null : before - row.getBoundingClientRect().top;
      row.animate(by === null ? [{ opacity: 0 }, {}] : [{ transform: `translateY(${by}px)` }, {}], {
        duration: 260,
        easing: EASE_OUT,
      });
    }
  }, [project.id]);

  const others = projects.filter(({ id, status }) => id !== project.id && status !== "done");
  return (
    <section
      className={styles.others}
      aria-label="Other projects"
      data-working={working || undefined}
    >
      <ul ref={list} className={styles.rows}>
        {others.map(({ id, name, color }) => {
          const place = home.projects.find(({ project_id }) => project_id === id);
          return (
            <li key={id} data-id={id}>
              <button
                type="button"
                className={styles.other}
                onClick={(event) => {
                  travel.current =
                    event.currentTarget.querySelector("strong")?.getBoundingClientRect() ?? null;
                  tops.current = new Map(
                    [...(list.current?.children ?? [])].map((row) => [
                      (row as HTMLElement).dataset.id ?? "",
                      row.getBoundingClientRect().top,
                    ]),
                  );
                  onProject(id);
                }}
              >
                <span className={styles.dot} style={{ background: color }} />
                <strong>{name}</strong>
                <span className={styles.when}>{since(place?.last_at ?? null)}</span>
                <span className={styles.next}>{place?.step?.text}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
