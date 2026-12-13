import { useCallback, useEffect, useState, type FormEvent } from "react";
import type { AiStatus } from "../bindings/AiStatus";
import type { ProviderId } from "../bindings/ProviderId";
import type { ProviderStatus } from "../bindings/ProviderStatus";
import type { Settings } from "../bindings/Settings";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { SelectField, TextField } from "../components/Field";
import { api, errorMessage } from "../lib/api";
import { count, date, time } from "../lib/format";
import type { SaveSettings } from "../lib/useSettings";
import styles from "./AiSettings.module.css";

const CHOICES = [
  { value: "claude_then_codex", label: "Claude Code, then Codex" },
  { value: "codex_then_claude", label: "Codex, then Claude Code" },
  { value: "claude", label: "Only Claude Code" },
  { value: "codex", label: "Only Codex" },
  { value: "api", label: "Custom endpoint" },
  { value: "none", label: "No AI" },
] as const;

const NAMES: Record<ProviderId, string> = {
  claude: "Claude Code",
  codex: "Codex",
  api: "Custom endpoint",
};

interface Props {
  settings: Settings;
  save: SaveSettings;
  tracking: Tracking | null;
}

export function AiSettings({ settings, save, tracking }: Props) {
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    api.aiStatus().then(
      (next) => {
        setStatus(next);
        setError(null);
      },
      (failure: unknown) => setError(errorMessage(failure)),
    );
  }, []);

  // Whether the endpoint is filled in depends on the settings, and a finished
  // card changes the counts.
  useEffect(load, [load, settings, tracking]);

  return (
    <>
      <p className={styles.note}>
        An AI can write your left-off notes. It only runs for projects where you turned on “Let AI
        read this repo”, and uses your own account.
      </p>
      <SelectField
        label="Who writes the notes"
        hint="The second one is asked if the first isn’t installed or fails"
        value={settings.ai_choice}
        options={CHOICES}
        onSave={(ai_choice) => save({ ai_choice })}
      />
      {error !== null && (
        <p className={styles.problem} role="alert">
          {error}
        </p>
      )}
      <ul className={styles.providers}>
        {status === null && error === null && <li>Looking for Claude Code and Codex…</li>}
        {status?.providers.map((provider) => (
          <ProviderRow key={provider.id} provider={provider} onChanged={load} />
        ))}
      </ul>

      <TextField
        label="Claude Code model"
        hint="Empty: Claude Code’s own default"
        placeholder="Default"
        value={settings.claude_model}
        onSave={(claude_model) => save({ claude_model })}
      />
      <TextField
        label="Codex model"
        hint="Empty: Codex’s own default"
        placeholder="Default"
        value={settings.codex_model}
        onSave={(codex_model) => save({ codex_model })}
      />
      <TextField
        label="Custom endpoint address"
        hint="Any OpenAI-compatible API, such as a local Ollama. It can’t open your files: it gets the commit messages, file names and uncommitted changes."
        placeholder="http://localhost:11434/v1"
        value={settings.api_base_url}
        onSave={(api_base_url) => save({ api_base_url })}
      />
      <TextField
        label="Custom endpoint model"
        hint="The model’s name at that endpoint"
        value={settings.api_model}
        onSave={(api_model) => save({ api_model })}
      />
      {status && <ApiKey isSet={status.has_api_key} onChanged={load} />}

      {status && (
        <div className={styles.log}>
          <p className={styles.note}>
            {status.calls === 0
              ? "No AI calls yet"
              : `${count(status.calls, "AI call")} so far, ${status.failed_calls.toLocaleString()} failed.`}
          </p>
          {status.failures.length > 0 && (
            <details>
              <summary>Failed calls</summary>
              {status.failures.map((failure) => (
                <div key={failure.id} className={styles.failure}>
                  <p>
                    <span className={styles.note}>
                      {date(failure.at)}, {time(failure.at)}
                    </span>{" "}
                    {failure.error}
                  </p>
                  {failure.output !== "" && <pre tabIndex={0}>{failure.output}</pre>}
                </div>
              ))}
            </details>
          )}
        </div>
      )}
    </>
  );
}

type TestState = "idle" | "running" | "signing" | "ok" | { error: string };

function ProviderRow({ provider, onChanged }: { provider: ProviderStatus; onChanged: () => void }) {
  const { id, found, version, blocked, signed_in: signedIn } = provider;
  const [test, setTest] = useState<TestState>("idle");

  const runTest = () => {
    setTest("running");
    api
      .testAi(id)
      .then(
        () => setTest("ok"),
        (failure: unknown) => setTest({ error: errorMessage(failure) }),
      )
      .finally(onChanged);
  };

  const signIn = () => {
    setTest("signing");
    api
      .signIn(id)
      .then(runTest, (failure: unknown) => setTest({ error: errorMessage(failure) }))
      .finally(onChanged);
  };

  const signedOut = signedIn === false && test !== "ok" && test !== "running";
  const missing = id === "api" ? "Not set up" : "Not installed";
  return (
    <li>
      <div>
        <strong>{NAMES[id]}</strong>{" "}
        <span className={styles.note}>{found ? (version ?? "Found") : missing}</span>
        {test === "running" && <p className={styles.note}>Asking for a one-word answer…</p>}
        {signedOut && test === "idle" && <p className={styles.problem}>Not signed in</p>}
        {test === "signing" && (
          <p className={styles.note}>
            Sign in on the page that opens in your browser. This continues by itself afterwards.
          </p>
        )}
        {test === "ok" && <p>It works</p>}
        {typeof test === "object" && (
          <p className={styles.problem} role="alert">
            {test.error}
          </p>
        )}
        {blocked !== null && <p className={styles.problem}>Turned off: {blocked}</p>}
      </div>
      {signedOut && (
        <Button kind="primary" disabled={test === "signing"} onClick={signIn}>
          {test === "signing" ? "Waiting…" : "Sign in"}
        </Button>
      )}
      {blocked !== null && !signedOut && (
        <Button onClick={() => void api.unblockAi(id).finally(onChanged)}>Turn back on</Button>
      )}
      {found && blocked === null && !signedOut && (
        <Button aria-label={`Test ${NAMES[id]}`} disabled={test === "running"} onClick={runTest}>
          Test
        </Button>
      )}
    </li>
  );
}

function ApiKey({ isSet, onChanged }: { isSet: boolean; onChanged: () => void }) {
  const [key, setKey] = useState("");
  const [error, setError] = useState<string | null>(null);

  const store = (value: string) => {
    api.setApiKey(value).then(
      () => {
        setKey("");
        setError(null);
        onChanged();
      },
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    store(key);
  };

  return (
    <form className={styles.key} onSubmit={submit}>
      <div>
        <label htmlFor="api-key">Custom endpoint key</label>
        <p className={styles.note}>
          {isSet
            ? "A key is stored in your system’s keychain. It’s never shown."
            : "Only if the endpoint needs one. It’s stored in your system’s keychain."}
        </p>
        {error !== null && (
          <p className={styles.problem} role="alert">
            {error}
          </p>
        )}
      </div>
      <div className={styles.keyRow}>
        {isSet ? (
          <Button onClick={() => store("")}>Remove key</Button>
        ) : (
          <>
            <input
              id="api-key"
              type="password"
              autoComplete="off"
              value={key}
              onChange={(event) => setKey(event.target.value)}
            />
            <Button type="submit" disabled={key.trim() === ""}>
              Save
            </Button>
          </>
        )}
      </div>
    </form>
  );
}
