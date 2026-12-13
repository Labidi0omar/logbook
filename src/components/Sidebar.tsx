import type { Timer } from "../bindings/Timer";
import { useMarker } from "../lib/useMarker";
import { PAGES, type PageId } from "../pages";
import { PAGE_ICONS } from "./pageIcons";
import styles from "./Sidebar.module.css";

interface Props {
  /** Null while search results are shown. */
  page: PageId | null;
  timer: Timer | null;
  /** How many inbox items have no project yet. */
  unsorted: number;
  query: string;
  onSearch: (query: string) => void;
  onPage: (page: PageId) => void;
}

export function Sidebar({ page, timer, unsorted, query, onSearch, onPage }: Props) {
  const list = useMarker<HTMLUListElement>("[aria-current]");
  return (
    <nav className={styles.sidebar} aria-label="Pages">
      <input
        type="search"
        className={styles.search}
        aria-label="Search history, notes, inbox and commits"
        placeholder="Search"
        value={query}
        onChange={(event) => onSearch(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape") onSearch("");
        }}
      />
      <ul ref={list} className={styles.pages}>
        {PAGES.map(({ id, title }) => {
          const PageIcon = PAGE_ICONS[id];
          return (
            <li key={id} data-page={id}>
              <button
                type="button"
                aria-current={id === page ? "page" : undefined}
                onClick={() => onPage(id)}
              >
                <PageIcon size={18} aria-hidden />
                {title}
                {id === "home" && timer && (
                  <span className={styles.live} role="img" aria-label="A session is running" />
                )}
                {id === "inbox" && unsorted > 0 && (
                  <span className={styles.count}>{unsorted.toLocaleString()}</span>
                )}
              </button>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
