const paths = {
  rules: "M3 5q5-2 9 0 4-2 9 0v15q-5-2-9 0-4-2-9 0z M12 5v15",
  cards: "M4 6l9-3 4 14-9 3z M16 5h5v15h-9",
  board: "M3 4h18v16H3z M3 10h18 M10 10v10",
  picture: "M3 3h18v18H3z M3 17l6-6 4 4 3-3 5 5 M15 7h2v2h-2z",
  download: "M12 3v12m-5-5 5 5 5-5 M4 15v5h16v-5",
  file: "M14 3H5v18h14V8z M14 3v5h5 M9 13h6 M9 17h4",
  link: "M10 13a5 5 0 0 0 7.1 0l3-3a5 5 0 0 0-7.1-7.1L11.3 4.6 M14 11a5 5 0 0 0-7.1 0l-3 3a5 5 0 0 0 7.1 7.1l1.7-1.7",
  next: "m9 6 6 6-6 6",
  folder: "M2 5h8l2 3h10v12H2z M2 11h20",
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
