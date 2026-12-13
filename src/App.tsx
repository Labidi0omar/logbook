import { useEffect, useRef, useState } from "react";
import styles from "./App.module.css";
import type { Home } from "./bindings/Home";
import type { Project } from "./bindings/Project";
import type { Tracking } from "./bindings/Tracking";
import { Button } from "./components/Button";
import { CommandPalette, type Command } from "./components/CommandPalette";
import { Sidebar } from "./components/Sidebar";
import { StuckDialog } from "./components/StuckDialog";
import { Toast } from "./components/Toast";
import { TopBar } from "./components/TopBar";
import { api, errorMessage } from "./lib/api";
import { useAdding } from "./lib/useAdding";
import { useHistory } from "./lib/useHistory";
import { travel } from "./lib/travel";
import { useTracking } from "./lib/useTracking";
import { useSettings } from "./lib/useSettings";
import { PAGES, type PageId } from "./pages";
import { HomePage, type ProjectTab } from "./pages/HomePage";
import { FirstRun } from "./pages/FirstRun";
import { GitPage, type GitTab } from "./pages/GitPage";
import { InboxPage } from "./pages/InboxPage";
import { GoalsPage } from "./pages/GoalsPage";
import { ProjectsPage } from "./pages/ProjectsPage";
import { SearchPage } from "./pages/SearchPage";
import { SettingsPage } from "./pages/SettingsPage";
import { WeekPage } from "./pages/WeekPage";

export function App() {
  const [page, setPage] = useState<PageId>("home");
  /** The project that was opened. Null: the first page has the one worked on last. */
  const [projectId, setProjectId] = useState<number | null>(null);
  const [tab, setTab] = useState<ProjectTab>("now");
  const [gitProject, setGitProject] = useState<number | null>(null);
  const [gitTab, setGitTab] = useState<GitTab>("repos");
  const [query, setQuery] = useState("");
  const { settings, loadError, save } = useSettings();
  const tracking = useTracking();

  const { data: home } = useHistory(api.getHome, tracking);

  const go = (next: PageId) => {
    setPage(next);
    setProjectId(null);
    setTab("now");
    setGitTab("repos");
    setGitProject(null);
    setQuery("");
  };
  const openProject = (id: number, on: ProjectTab = "now") => {
    go("home");
    setProjectId(id);
    setTab(on);
  };
  const goToCommits = (project: number) => {
    go("git");
    setGitProject(project);
    setGitTab("commits");
  };

  const projects = latestFirst(tracking, home);
  const { timer = null } = tracking ?? {};
  const open =
    projects.find(({ id }) => id === (projectId ?? timer?.project_id)) ??
    projects.find(({ status }) => status !== "done") ??
    projects[0];

  const searching = query.trim() !== "";
  // What is added while a project is on screen goes straight to that project.
  const onScreen = page === "home" && !searching ? open : undefined;
  const target = {
    projectId: onScreen?.id ?? null,
    name: onScreen?.name ?? "the inbox",
  };
  const { dragging, notice, setNotice } = useAdding(target);

  const [stuckOn, setStuckOn] = useState<number | null>(null);
  const [question, setQuestion] = useState("");
  /** From the hotkey or the tray: most likely about what is being worked on. */
  const openStuck = () => {
    // It is already open, maybe about another project.
    if (!tracking || stuckOn !== null) return;
    const id = timer?.project_id ?? open?.id;
    if (id === undefined) go("projects");
    else setStuckOn(id);
  };
  const latestOpenStuck = useRef(openStuck);
  useEffect(() => {
    latestOpenStuck.current = openStuck;
  });
  useEffect(() => {
    const listening = api.onStuck(() => latestOpenStuck.current());
    return () => {
      listening.then(
        (stop) => stop(),
        () => undefined,
      );
    };
  }, []);

  useEffect(() => {
    api.startupNotice().then(
      (text) => text !== null && setNotice({ text, failed: false }),
      (error: unknown) => setNotice({ text: errorMessage(error), failed: true }),
    );
  }, [setNotice]);

  const [paletteOpen, setPaletteOpen] = useState(false);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const isShortcut =
        (event.ctrlKey || event.metaKey) &&
        !event.shiftKey &&
        !event.altKey &&
        event.key.toLowerCase() === "k";
      // Handled already: new hotkeys are being pressed in Settings.
      if (!isShortcut || event.defaultPrevented) return;
      event.preventDefault();
      if (!document.querySelector("dialog[open]")) setPaletteOpen(true);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const session = (action: Promise<unknown>) => {
    action.catch((error: unknown) => setNotice({ text: errorMessage(error), failed: true }));
  };
  const commands = (): Command[] => {
    const running = projects.find(({ id }) => id === tracking?.timer?.project_id);
    const startable = projects.filter((p) => p.status === "active" && p !== running);
    return [
      ...(running
        ? [
            {
              label: `Stop session on ${running.name}`,
              color: running.color,
              run: () => session(api.stopSession()),
            },
          ]
        : []),
      ...startable.map(({ id, name, color }) => ({
        label: `Start session on ${name}`,
        color,
        run: () => session(api.startSession(id)),
      })),
      { label: "I’m stuck", run: openStuck },
      ...projects.map(({ id, name, color }) => ({
        label: `Open ${name}`,
        color,
        run: () => openProject(id),
      })),
      ...PAGES.map(({ id, title }) => ({
        label: `Go to ${title}`,
        run: () => go(id),
      })),
    ];
  };

  const shown = searching ? null : page;
  // A project that was opened belongs to the list of projects.
  const marked = shown === "home" && projectId !== null ? "projects" : shown;

  /** Pages are below each other in the sidebar, so that is how they move. */
  const travelTo = (next: PageId) => {
    const at = (page: PageId | null) => PAGES.findIndex(({ id }) => id === page);
    if (next === marked) go(next);
    else travel(at(next) > at(marked) ? "down" : "up", "main", () => go(next));
  };
  const travelInto = (id: number) => travel("in", "main", () => openProject(id), id);

  return (
    <div className={styles.app}>
      <Sidebar
        page={marked}
        timer={timer}
        unsorted={tracking?.unsorted_items ?? 0}
        query={query}
        onSearch={setQuery}
        onPage={travelTo}
      />
      <TopBar
        title={
          searching
            ? "Search"
            : shown === "home"
              ? (open?.name ?? "Logbook")
              : (PAGES.find(({ id }) => id === page)?.title ?? "")
        }
        color={onScreen?.color}
        page={marked}
        onSearch={() => setPaletteOpen(true)}
        onPage={travelTo}
      />
      <main className={styles.content} key={shown}>
        {loadError !== null && (
          <div className={styles.banner} role="alert">
            <p>{loadError} If this stays after a restart, bring back a backup in Settings.</p>
            {page !== "settings" && <Button onClick={() => go("settings")}>Open Settings</Button>}
          </div>
        )}
        {tracking?.warnings.map((warning) => (
          <div key={warning} className={styles.banner} role="alert">
            <p>
              {warning} Logbook turned it off. If you made that change yourself, you can turn it
              back on in Settings.
            </p>
            {page !== "settings" && <Button onClick={() => go("settings")}>Open Settings</Button>}
          </div>
        ))}
        {searching && (
          <SearchPage
            query={query}
            tracking={tracking}
            onOpen={(id, kind) => {
              if (id === null) go("inbox");
              else if (kind === "commits") goToCommits(id);
              else if (kind === "plan") openProject(id, "plan");
              else openProject(id, kind === "entries" || kind === "chats" ? "history" : "details");
            }}
          />
        )}
        {shown === "home" &&
          tracking &&
          (open && home ? (
            <HomePage
              project={open}
              projects={projects}
              tracking={tracking}
              home={home}
              tab={tab}
              onTab={setTab}
              onBack={
                projectId === null
                  ? undefined
                  : () => travel("out", "main", () => go("projects"), open.id)
              }
              onProject={(id) => openProject(id)}
              onStuck={() => setStuckOn(open.id)}
              onCommits={() => goToCommits(open.id)}
              onNotice={setNotice}
            />
          ) : (
            projects.length === 0 && (
              <FirstRun tracking={tracking} onCreated={(id) => openProject(id)} />
            )
          ))}
        {shown === "git" && (
          <GitPage
            tracking={tracking}
            tab={gitTab}
            onTab={setGitTab}
            projectId={gitProject}
            onFilter={setGitProject}
            onOpenProject={travelInto}
          />
        )}
        {shown === "projects" && (
          <ProjectsPage tracking={tracking} projects={projects} home={home} onOpen={travelInto} />
        )}
        {shown === "inbox" && (
          <InboxPage
            tracking={tracking}
            settings={settings}
            onOpenSettings={() => go("settings")}
            onNotice={setNotice}
          />
        )}
        {shown === "week" && <WeekPage tracking={tracking} />}
        {shown === "settings" && (
          <SettingsPage settings={settings} save={save} tracking={tracking} />
        )}
        {shown === "goals" && <GoalsPage tracking={tracking} />}
      </main>
      {tracking && stuckOn !== null && (
        <StuckDialog
          projects={tracking.projects}
          initialId={stuckOn}
          question={question}
          onQuestion={setQuestion}
          onDone={(text) => {
            setQuestion("");
            setNotice({ text, failed: false });
          }}
          onClose={() => setStuckOn(null)}
        />
      )}
      {paletteOpen && (
        <CommandPalette
          commands={commands()}
          onSearch={setQuery}
          onClose={() => setPaletteOpen(false)}
        />
      )}
      {dragging && <div className={styles.drop}>Drop to add to {target.name}</div>}
      <Toast notice={notice} onClose={() => setNotice(null)} />
    </div>
  );
}

/** The project with the latest session first. */
function latestFirst(tracking: Tracking | null, home: Home | null): Project[] {
  const at = new Map(home?.projects.map((place) => [place.project_id, place.last_at ?? 0]));
  return [...(tracking?.projects ?? [])].sort((a, b) => (at.get(b.id) ?? 0) - (at.get(a.id) ?? 0));
}
