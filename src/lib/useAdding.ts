import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorMessage } from "./api";

export interface Notice {
  text: string;
  failed: boolean;
  undo?: () => void;
}

interface Target {
  /** Null: the inbox. */
  projectId: number | null;
  name: string;
}

/**
 * Adds files dropped on the window, and images and text pasted outside a text
 * field, to the target.
 */
export function useAdding(target: Target) {
  const [dragging, setDragging] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  // The listeners stay the same while the user moves between pages.
  const latest = useRef(target);
  useEffect(() => {
    latest.current = target;
  });

  /** `add` returns what couldn't be added, if anything. */
  const run = useCallback((add: (projectId: number | null) => Promise<string[]>) => {
    const { projectId, name } = latest.current;
    add(projectId).then(
      (problems) =>
        setNotice(
          problems.length === 0
            ? { text: `Added to ${name}`, failed: false }
            : { text: problems.join(" "), failed: true },
        ),
      (failure: unknown) => setNotice({ text: errorMessage(failure), failed: true }),
    );
  }, []);

  useEffect(() => {
    const listening = api.onFilesDragged((event) => {
      if (event.type === "over") return;
      setDragging(event.type === "enter" && event.paths.length > 0);
      if (event.type !== "drop") return;
      const { paths } = event;
      if (paths.length > 0) run((projectId) => api.addFiles(paths, projectId));
      else setNotice({ text: "Only files can be dropped. Try copy and paste.", failed: true });
    });
    return () => {
      listening.then(
        (stop) => stop(),
        () => undefined,
      );
    };
  }, [run]);

  useEffect(() => {
    const onPaste = (event: ClipboardEvent) => {
      const field = event.target instanceof Element && event.target.closest("input, textarea");
      const { clipboardData: clipboard } = event;
      if (field || !clipboard || document.querySelector("dialog[open]")) return;
      const files = [...clipboard.files];
      const text = clipboard.getData("text/plain");
      // A spreadsheet also offers a picture of the copied cells, so text goes first.
      if (text.trim() !== "") {
        run((projectId) => api.addText(text, projectId).then(() => []));
      } else if (files.length > 0) {
        run(async (projectId) => {
          for (const file of files) await api.addPastedFile(file, projectId);
          return [];
        });
      }
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [run]);

  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(
      () => setNotice(null),
      notice.failed ? 12_000 : notice.undo ? 7_000 : 4_000,
    );
    return () => clearTimeout(timer);
  }, [notice]);

  return { dragging, notice, setNotice };
}
