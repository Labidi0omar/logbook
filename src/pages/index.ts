export const PAGES = [
  { id: "dashboard", title: "Dashboard" },
  { id: "projects", title: "Projects" },
  { id: "inbox", title: "Inbox" },
  { id: "goals", title: "Goals" },
  { id: "week", title: "Week" },
  { id: "settings", title: "Settings" },
] as const;

export type PageId = (typeof PAGES)[number]["id"];
