const paths = {
  apps: "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
  saved: "M6 4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v17l-6-4-6 4z",
  settings: "M3 6h4m4 0h10 M3 12h10m4 0h4 M3 18h4m4 0h10 M7 6a2 2 0 1 0 4 0 2 2 0 1 0-4 0 M13 12a2 2 0 1 0 4 0 2 2 0 1 0-4 0 M7 18a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
  lock: "M5 10h14v11H5z M8 10V7a4 4 0 0 1 8 0v3 M12 14v3",
  bounty: "M7 3h10v6a5 5 0 0 1-10 0z M7 5H3v2q0 4 5 4 M17 5h4v2q0 4-5 4 M12 14v6 M8 21h8",
  quick: "M14 2 4 14h7l-1 8 10-12h-7z",
  friend: "M3 8h17l-4-4 M21 16H4l4 4",
  solo: "M12 3a3 3 0 1 0 0 6 3 3 0 1 0 0-6 M8 10h8 M10 10q0 6-4 8v3h12v-3q-4-2-4-8",
  online: "M5 19 19 5 M6 5h13v13",
  local: "M3 4h18v13H3z M12 17v4 M8 21h8",
};

export type GymIconName = keyof typeof paths;

export function GymIcon({ name }: { name: GymIconName }) {
  return <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none"
    stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round">
    <path d={paths[name]} />
  </svg>;
}
