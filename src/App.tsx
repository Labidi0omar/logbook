import { useEffect, useRef, useState } from "react";
import styles from "./App.module.css";
import { Button } from "./components/Button";
import { CommandPalette, type Command } from "./components/CommandPalette";
import { Sidebar } from "./components/Sidebar";
import { StuckDialog } from "./components/StuckDialog";
import { api, errorMessage } from "./lib/api";
import { useAdding } from "./lib/useAdding";
import { useTracking } from "./lib/useTracking";
import { useSettings } from "./lib/useSettings";
import { PAGES, type PageId } from "./pages";
import { DashboardPage } from "./pages/DashboardPage";
import { InboxPage } from "./pages/InboxPage";
import { GoalsPage } from "./pages/GoalsPage";
import { ProjectsPage } from "./pages/ProjectsPage";
import { SearchPage } from "./pages/SearchPage";
import { SettingsPage } from "./pages/SettingsPage";
import { WeekPage } from "./pages/WeekPage";

export function App() {
  const [page, setPage] = useState<PageId>("dashboard");
  const [projectId, setProjectId] = useState<number | null>(null);
  const [query, setQuery] = useState("");
  const { settings, loadError, save } = useSettings();
  const tracking = useTracking();

  const go = (next: PageId, project: number | null = null) => {
    setPage(next);
    setProjectId(project);
    setQuery("");
  };

  const searching = query.trim() !== "";
  // On a project's own page, what is added goes straight to that project.
  const open =
    page === "projects" && !searching
      ? tracking?.projects.find((project) => project.id === projectId)
      : undefined;
  const target = { projectId: open?.id ?? null, name: open?.name ?? "the inbox" };
  const { dragging, notice, setNotice } = useAdding(target);

  const [stuckOn, setStuckOn] = useState<number | null>(null);
  const [question, setQuestion] = useState("");
  /** From the hotkey or the tray: most likely about what is being worked on. */
  const openStuck = () => {
    // It is already open, maybe about another project.
    if (!tracking || stuckOn !== null) return;
    const latest = tracking.projects
      .filter(({ status }) => status === "active")
      .sort((a, b) => (b.last_commit_at ?? 0) - (a.last_commit_at ?? 0))[0];
    const id = tracking.timer?.project_id ?? open?.id ?? (latest ?? tracking.projects[0])?.id;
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
      listening.then((stop) => stop(), () => undefined);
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
    const projects = tracking?.projects ?? [];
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
        run: () => go("projects", id),
      })),
      ...PAGES.map(({ id, title }) => ({ label: `Go to ${title}`, run: () => go(id) })),
    ];
  };

  const shown = searching ? null : page;

  return (
    <div className={styles.app}>
      <Sidebar
        current={shown}
        unsorted={tracking?.unsorted_items ?? 0}
        query={query}
        onSearch={setQuery}
        onSelect={(next) => go(next)}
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
            onOpen={(id) => (id === null ? go("inbox") : go("projects", id))}
          />
        )}
        {shown === "dashboard" && (
          <DashboardPage
            tracking={tracking}
            onOpenProject={(id) => go("projects", id)}
            onOpenProjects={() => go("projects")}
            onOpenInbox={() => go("inbox")}
            onOpenGoals={() => go("goals")}
          />
        )}
        {shown === "projects" && (
          <ProjectsPage
            tracking={tracking}
            openId={projectId}
            onOpen={setProjectId}
            onStuck={setStuckOn}
          />
        )}
        {shown === "inbox" && (
          <InboxPage
            tracking={tracking}
            settings={settings}
            onOpenSettings={() => go("settings")}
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
      <div className={styles.notices} role="status">
        {notice && (
          <p className={notice.failed ? styles.failed : undefined}>{notice.text}</p>
        )}
      </div>
    </div>
  );
}
