export const PAGES = [
  { id: "home", title: "Home" },
  { id: "projects", title: "Projects" },
  { id: "git", title: "Git" },
  { id: "inbox", title: "Inbox" },
  { id: "goals", title: "Goals" },
  { id: "week", title: "Week" },
  { id: "settings", title: "Settings" },
] as const;

export type PageId = (typeof PAGES)[number]["id"];
