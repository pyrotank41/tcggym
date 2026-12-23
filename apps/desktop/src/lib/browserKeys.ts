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
  // A file or link dropped on the window would open in place of the app. The table handles its own cards first,
  // and text can still be dropped in a text field.
  const drop = (event: DragEvent) => {
    if (event.defaultPrevented || !event.dataTransfer) return;
    const field = event.target instanceof Element && event.target.closest("input, textarea, [contenteditable]");
    if (field && !event.dataTransfer.types.includes("Files")) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "none";
  };
  target.addEventListener("keydown", key);
  target.addEventListener("contextmenu", menu);
  target.addEventListener("dragover", drop);
  target.addEventListener("drop", drop);
  return () => {
    target.removeEventListener("keydown", key);
    target.removeEventListener("contextmenu", menu);
    target.removeEventListener("dragover", drop);
    target.removeEventListener("drop", drop);
  };
}
