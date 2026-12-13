import type { InboxItem } from "../bindings/InboxItem";
import type { Story } from "../bindings/Story";
import { Preview } from "../components/InboxItems";
import { date } from "../lib/format";
import { sessionTitle } from "../lib/sessionTitle";
import styles from "./ProjectScreenshots.module.css";

interface Props {
  items: InboxItem[];
  story: Story;
}

/** Every picture of the project, the first one first, to see how it grew. */
export function ProjectScreenshots({ items, story }: Props) {
  const pictures = items.filter(({ kind }) => kind === "image").sort((a, b) => a.at - b.at);
  const sessionOf = (id: number) =>
    story.sessions.find(({ features, notes }) =>
      [...features, ...notes].some((entry) => entry.items.some((item) => item.id === id)),
    );

  if (pictures.length === 0) {
    return (
      <p className={styles.dim}>
        No screenshots yet. Paste one with Ctrl+V, drop it on this page, or add it to a session
        under History.
      </p>
    );
  }
  return (
    <ul className={styles.grid}>
      {pictures.map((item) => {
        const session = sessionOf(item.id);
        const title = session && session.source !== "me" ? sessionTitle(session) : "";
        return (
          <li key={item.id}>
            <Preview item={item} />
            <p className={styles.title} title={item.note || title}>
              {item.note || title}
            </p>
            <p className={styles.at}>{date(item.at)}</p>
          </li>
        );
      })}
    </ul>
  );
}
