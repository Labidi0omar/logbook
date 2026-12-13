import { useEffect, useState } from "react";
import type { HotkeyProblems } from "../bindings/HotkeyProblems";
import type { Settings } from "../bindings/Settings";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { ListField, NumberField, SelectField } from "../components/Field";
import { HotkeyField } from "../components/HotkeyField";
import { api, errorMessage } from "../lib/api";
import type { SaveSettings } from "../lib/useSettings";
import { AgentLinks } from "../components/AgentLinks";
import { GitHubAccount } from "../components/GitHubAccount";
import { AiSettings } from "./AiSettings";
import { DataSettings } from "./DataSettings";
import styles from "./SettingsPage.module.css";

const THEMES = [
  { value: "system", label: "Same as system" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
] as const;

const CLAUDE_IN = [
  { value: "app", label: "The Claude app" },
  { value: "terminal", label: "A terminal" },
] as const;

interface Props {
  /** Null while loading, or when the database can't be read. */
  settings: Settings | null;
  save: SaveSettings;
  tracking: Tracking | null;
}

export function SettingsPage({ settings, save, tracking }: Props) {
  return (
    <div className={styles.page}>
      <h1>Settings</h1>
      {settings && (
        <>
          <p className={styles.lead}>Changes are saved when you leave a field</p>
          <section className={styles.section}>
            <h2>Appearance</h2>
            <SelectField
              label="Theme"
              hint="Applies right away"
              value={settings.theme}
              options={THEMES}
              onSave={(theme) => save({ theme })}
            />
          </section>

          <section className={styles.section}>
            <h2>GitHub</h2>
            <GitHubAccount tracking={tracking} />
          </section>

          <section className={styles.section}>
            <h2>Tracking</h2>
            <p className={styles.note}>A change here updates your past work time and streak too</p>
            <ListField
              label="Your other commit emails"
              hint="One per line. The emails in your git config and on GitHub, if you sign in, are always included."
              placeholder="you@example.com"
              value={settings.author_emails}
              onSave={(author_emails) => save({ author_emails })}
            />
            <ListField
              label="Commits to ignore"
              hint="One regular expression per line, matched against the commit message"
              value={settings.ignore_patterns}
              onSave={(ignore_patterns) => save({ ignore_patterns })}
            />
            <NumberField
              label="Day ends at"
              hint="Work before this hour counts for the day before"
              unit=":00"
              value={settings.day_cutoff_hour}
              onSave={(day_cutoff_hour) => save({ day_cutoff_hour })}
            />
            <NumberField
              label="Session gap"
              hint="A longer break between two commits starts a new session"
              unit="minutes"
              value={settings.session_gap_minutes}
              onSave={(session_gap_minutes) => save({ session_gap_minutes })}
            />
            <NumberField
              label="Lead-in time"
              hint="Added to each session for the work before its first commit"
              unit="minutes"
              value={settings.session_lead_in_minutes}
              onSave={(session_lead_in_minutes) => save({ session_lead_in_minutes })}
            />
            <NumberField
              label="Active project limit"
              hint="From 1 to 3. To work on another project, you freeze one first."
              value={settings.active_project_limit}
              onSave={(active_project_limit) => save({ active_project_limit })}
            />
            <label className={styles.check}>
              <input
                type="checkbox"
                checked={settings.count_chats}
                onChange={(event) => void save({ count_chats: event.target.checked })}
              />
              <span>
                Count time with Claude Code as work time
                <span className={styles.checkHint}>
                  From your request until Claude is done, also without a commit. A pause of more
                  than 15 minutes doesn’t count.
                </span>
              </span>
            </label>
          </section>

          <Hotkeys settings={settings} save={save} />

          <section className={styles.section}>
            <h2>Inbox</h2>
            <WatchedFolder
              folder={settings.inbox_folder}
              onSave={(inbox_folder) => save({ inbox_folder })}
            />
          </section>

          <section className={styles.section}>
            <h2>AI notes</h2>
            <AiSettings settings={settings} save={save} tracking={tracking} />
          </section>
        </>
      )}

      <section className={styles.section}>
        <h2>History</h2>
        <div>
          <AgentLinks />
        </div>
        {settings && (
          <SelectField
            label="Open Claude Code in"
            hint="Without the Claude app, Logbook uses a terminal"
            value={settings.claude_in}
            options={CLAUDE_IN}
            onSave={(claude_in) => save({ claude_in })}
          />
        )}
        {settings && (
          <label className={styles.check}>
            <input
              type="checkbox"
              checked={settings.read_chats}
              onChange={(event) => void save({ read_chats: event.target.checked })}
            />
            <span>
              Read my Claude Code sessions
              <span className={styles.checkHint}>
                Reads the sessions Claude Code keeps on this computer, and only stores the parts
                about your linked repos. Nothing is sent anywhere. Turning it off keeps what was
                read.
              </span>
            </span>
          </label>
        )}
      </section>
      <Startup />
      <DataSettings />
    </div>
  );
}

function Hotkeys({ settings, save }: { settings: Settings; save: SaveSettings }) {
  const [problems, setProblems] = useState<HotkeyProblems | null>(null);

  useEffect(() => {
    api.hotkeyProblems().then(setProblems, () => setProblems(null));
  }, [settings]);

  return (
    <section className={styles.section}>
      <h2>Hotkeys</h2>
      <p className={styles.note}>
        They work in every program while Logbook runs. Click one, then press the new keys. Esc keeps
        the old ones. Inside Logbook, Ctrl+K opens a list of everything you can do.
      </p>
      <HotkeyField
        label="Show or hide Logbook"
        hint="Brings the window forward, or hides it in the tray"
        value={settings.window_hotkey}
        problem={problems?.window ?? null}
        onSave={(window_hotkey) => save({ window_hotkey })}
      />
      <HotkeyField
        label="I’m stuck"
        hint="Opens a panel that hands your problem to Claude Code or Codex"
        value={settings.stuck_hotkey}
        problem={problems?.stuck ?? null}
        onSave={(stuck_hotkey) => save({ stuck_hotkey })}
      />
    </section>
  );
}

/** Not in the settings table: the system has the last word on this. */
function Startup() {
  const [on, setOn] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = () =>
    api.startsWithSystem().then(setOn, (failure: unknown) => setError(errorMessage(failure)));
  useEffect(() => {
    load();
  }, []);

  const change = async (next: boolean) => {
    try {
      await api.setStartsWithSystem(next);
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    }
    await load();
  };

  return (
    <section className={styles.section}>
      <h2>Startup</h2>
      <label className={styles.check}>
        <input
          type="checkbox"
          disabled={on === null}
          checked={on ?? false}
          onChange={(event) => void change(event.target.checked)}
        />
        <span>
          Start Logbook when you sign in to your computer
          <span className={styles.checkHint}>It starts in the tray, without opening a window</span>
        </span>
      </label>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </section>
  );
}

interface WatchedFolderProps {
  /** Empty: off. */
  folder: string;
  onSave: (folder: string) => Promise<void>;
}

function WatchedFolder({ folder, onSave }: WatchedFolderProps) {
  const [error, setError] = useState<string | null>(null);

  const run = (action: Promise<void>) => {
    action.then(
      () => setError(null),
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };
  const pick = async () => {
    const picked = await api.pickFolder("Choose a folder to watch");
    if (picked !== null) await onSave(picked);
  };

  return (
    <>
      <p className={styles.note}>
        Pick a folder your phone syncs its screenshots to, for example with Syncthing or Google
        Drive. Files that arrive from then on are copied into the inbox. The originals stay, and
        subfolders are ignored.
      </p>
      <div className={styles.folder}>
        {folder === "" ? <span>No folder is watched</span> : <code>{folder}</code>}
        <div className={styles.buttons}>
          <Button onClick={() => run(pick())}>
            {folder === "" ? "Choose a folder…" : "Change…"}
          </Button>
          {folder !== "" && <Button onClick={() => run(onSave(""))}>Stop watching</Button>}
        </div>
      </div>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </>
  );
}
