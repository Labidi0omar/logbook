import { useEffect, useRef, useState, type ClipboardEvent, type FormEvent } from "react";
import type { Moment } from "../bindings/Moment";
import { api, errorMessage } from "../lib/api";
import { Button } from "./Button";
import styles from "./EntryNote.module.css";

interface Props {
  projectId: number;
  /** Null makes a new one. */
  entryId: number | null;
  /** Where a new one belongs. */
  moment?: Moment;
  note: string;
  onClose: () => void;
}

const NOW: Moment = { session: "", at: null };

/** The user's own words and pictures, in a project's history. */
export function EntryNote({ projectId, entryId, moment = NOW, note, onClose }: Props) {
  const [text, setText] = useState(note);
  const [files, setFiles] = useState<File[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  // Set once the entry is there, so that trying again doesn't make another one.
  const saved = useRef(entryId);

  const onPaste = (event: ClipboardEvent) => {
    const pasted = [...event.clipboardData.files];
    // A spreadsheet also offers a picture of the copied cells.
    if (pasted.length === 0 || event.clipboardData.getData("text/plain").trim() !== "") return;
    event.preventDefault();
    setFiles((before) => [...before, ...pasted]);
  };

  const save = async () => {
    setBusy(true);
    let left = files;
    try {
      if (saved.current === null) saved.current = await api.addNote(projectId, moment, text);
      else await api.setEntryNote(saved.current, text);
      for (const file of files) {
        await api.addPastedFile(file, projectId, saved.current);
        left = left.slice(1);
      }
      onClose();
    } catch (failure) {
      // What is in the list still has to be added.
      setFiles(left);
      setError(errorMessage(failure));
      setBusy(false);
    }
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void save();
  };

  const empty = text.trim() === "" && files.length === 0 && note === "";
  return (
    <form
      className={styles.form}
      onSubmit={submit}
      onKeyDown={(event) => {
        if (event.key === "Escape" && text === note && files.length === 0) onClose();
        if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && !empty && !busy) {
          event.preventDefault();
          void save();
        }
      }}
    >
      <textarea
        autoFocus
        aria-label="Your note"
        placeholder="What do you want to remember? Paste screenshots here too."
        rows={Math.min(12, Math.max(3, text.split("\n").length + 1))}
        value={text}
        onChange={(event) => setText(event.target.value)}
        onPaste={onPaste}
      />
      {files.length > 0 && (
        <ul className={styles.files}>
          {files.map((file, index) => (
            <li key={index}>
              <Thumbnail file={file} />
              <Button
                kind="quiet"
                aria-label={`Remove ${file.name}`}
                disabled={busy}
                onClick={() => setFiles(files.filter((other) => other !== file))}
              >
                Remove
              </Button>
            </li>
          ))}
        </ul>
      )}
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      <div className={styles.actions}>
        <Button kind="primary" type="submit" disabled={busy || empty}>
          Save
        </Button>
        <Button disabled={busy} onClick={onClose}>
          Cancel
        </Button>
        <Button kind="quiet" disabled={busy} onClick={() => picker.current?.click()}>
          Add pictures or files…
        </Button>
        <input
          ref={picker}
          type="file"
          multiple
          hidden
          aria-label="Pictures or files"
          onChange={(event) => {
            const picked = [...(event.target.files ?? [])];
            setFiles((before) => [...before, ...picked]);
            // So that the same file can be picked again after removing it.
            event.target.value = "";
          }}
        />
      </div>
    </form>
  );
}

function Thumbnail({ file }: { file: File }) {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!file.type.startsWith("image/")) return;
    const reader = new FileReader();
    reader.onload = () => setUrl(String(reader.result));
    reader.readAsDataURL(file);
    return () => reader.abort();
  }, [file]);
  return url === null ? <span>{file.name}</span> : <img src={url} alt={file.name} />;
}
