import { PAGES, type PageId } from "../pages";
import styles from "./Sidebar.module.css";

/** 16×16 line icons. */
const ICONS: Record<PageId, string> = {
  dashboard: "M2.5 2.5h4.5v6h-4.5zM9 2.5h4.5v3.5H9zM9 8h4.5v5.5H9zM2.5 10.5h4.5v3h-4.5z",
  projects: "M2 12.5v-9h4l1.5 2H14v7z",
  inbox: "M2 9.5 4 3h8l2 6.5v3.5H2zM2 9.5h3.5L6.5 11h3l1-1.5H14",
  goals: "M4 14V2.5M4 3h8.5l-2 2.75 2 2.75H4",
  week: "M3 13.5v-4M6.3 13.5v-8M9.6 13.5v-6M13 13.5v-11",
  settings: "M2 4.5h6.5M12 4.5h2M2 11.5h2M7.5 11.5H14M10.25 2.75v3.5M5.75 9.75v3.5",
};

interface Props {
  /** Null while search results are shown. */
  current: PageId | null;
  /** How many inbox items have no project yet. */
  unsorted: number;
  query: string;
  onSearch: (query: string) => void;
  onSelect: (page: PageId) => void;
}

export function Sidebar({ current, unsorted, query, onSearch, onSelect }: Props) {
  return (
    <nav className={styles.sidebar} aria-label="Pages">
      <input
        type="search"
        className={styles.search}
        aria-label="Search notes, inbox and commits"
        placeholder="Search"
        value={query}
        onChange={(event) => onSearch(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape") onSearch("");
        }}
      />
      {PAGES.map(({ id, title }) => (
        <button
          key={id}
          type="button"
          className={styles.item}
          aria-current={id === current ? "page" : undefined}
          onClick={() => onSelect(id)}
        >
          <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <path d={ICONS[id]} />
          </svg>
          {title}
          {id === "inbox" && unsorted > 0 && (
            <span className={styles.unsorted}>{unsorted.toLocaleString()}</span>
          )}
        </button>
      ))}
    </nav>
  );
}
