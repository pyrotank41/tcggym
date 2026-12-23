/** The app runs in a browser view. Reloading it or opening the browser's own menu would interrupt a game. */
export function blockBrowserControls(target: Window = window) {
  const key = (event: KeyboardEvent) => {
    if (event.key === "F5" || ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "r"))
      event.preventDefault();
  };
  const menu = (event: MouseEvent) => {
    // Text fields and selected text keep the menu for copy and paste.
    const element = event.target instanceof Element ? event.target : null;
    if (element?.closest("input, textarea, [contenteditable]") || target.getSelection()?.toString()) return;
    event.preventDefault();
  };
  target.addEventListener("keydown", key);
  target.addEventListener("contextmenu", menu);
  return () => {
    target.removeEventListener("keydown", key);
    target.removeEventListener("contextmenu", menu);
  };
}
