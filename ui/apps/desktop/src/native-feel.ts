/**
 * @file The shell's window chrome and keyboard shortcuts. Native windows
 * suppress browser-specific keys and context menus, with an exception for
 * text fields. The browser preview keeps its usual browser behavior.
 */

/** The parts of a key press that decide whether it is one of the browser's own. */
export interface KeyPress {
  readonly key: string;
  readonly metaKey: boolean;
  readonly ctrlKey: boolean;
  readonly altKey: boolean;
  readonly shiftKey: boolean;
}

function isMac(): boolean {
  return navigator.userAgent.includes('Macintosh');
}

/** Describes where the window's controls are drawn relative to the view. */
export function windowChrome(
  inApplicationWindow: boolean,
): 'browser' | 'mac-overlay' | 'native-title-bar' {
  if (!inApplicationWindow) {
    return 'browser';
  }
  return isMac() ? 'mac-overlay' : 'native-title-bar';
}

/** Reports whether the platform's main shortcut modifier is pressed. */
function hasShortcutModifier(press: KeyPress, onMac: boolean): boolean {
  return onMac ? press.metaKey : press.ctrlKey;
}

/**
 * The keys that, held with Command on a Mac or Control elsewhere, ask the
 * browser for something a page has: reload, print, find, save the page, view
 * its source, and its history.
 */
const BROWSER_KEYS_WITH_COMMAND = new Set(['r', 'p', 'f', 'g', 's', 'u', '[', ']']);

/** The keys that ask the browser for something on their own: reload, and its find bar. */
const BROWSER_KEYS_ALONE = new Set(['F3', 'F5', 'BrowserBack', 'BrowserForward', 'BrowserRefresh']);

/**
 * Reports whether `press` asks the browser for something only a web page
 * has, which the application's window should not do. Command is the Meta key
 * on a Mac, `onMac`, and Control elsewhere. On a Mac, Control with a letter
 * moves the cursor in a text field, as Control+F moves it forward, so it is
 * left alone. Alt with an arrow goes back or forward.
 */
export function isBrowserKey(press: KeyPress, onMac: boolean): boolean {
  if (BROWSER_KEYS_ALONE.has(press.key)) return true;
  if (press.altKey && (press.key === 'ArrowLeft' || press.key === 'ArrowRight')) return true;
  return (
    hasShortcutModifier(press, onMac) && BROWSER_KEYS_WITH_COMMAND.has(press.key.toLowerCase())
  );
}

/** Listens for the sidebar shortcut and returns what removes the listener. */
export function listenForSidebarShortcut(toggleSidebar: () => void): () => void {
  function onSidebarKeyDown(event: KeyboardEvent): void {
    if (event.key === 'b' && !event.altKey && hasShortcutModifier(event, isMac())) {
      event.preventDefault();
      toggleSidebar();
    }
  }

  window.addEventListener('keydown', onSidebarKeyDown);
  return () => {
    window.removeEventListener('keydown', onSidebarKeyDown);
  };
}

/** Reports whether `target` is a target text is typed into, which keeps the browser's menu for copy and paste. */
function isEditableTarget(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target.isContentEditable)
  );
}

/** Keeps the browser's menu from opening, except where text is typed. */
function onContextMenu(event: MouseEvent): void {
  if (!isEditableTarget(event.target)) event.preventDefault();
}

/**
 * Keeps the browser from acting on its own keys. The view's own handlers still
 * see them. The platform is read here, when a key is pressed, so the module
 * reads nothing of the browser when it is loaded.
 */
function onKeyDown(event: KeyboardEvent): void {
  if (isBrowserKey(event, isMac())) event.preventDefault();
}

/**
 * Turns off the browser's own menu, except where text is typed, and the
 * browser's own keys. Returns what turns them back on.
 */
export function behaveLikeAnApplication(): () => void {
  // Capture comes before any handler on the page, so no part of the view sees these first.
  document.addEventListener('contextmenu', onContextMenu, { capture: true });
  document.addEventListener('keydown', onKeyDown, { capture: true });
  return () => {
    document.removeEventListener('contextmenu', onContextMenu, { capture: true });
    document.removeEventListener('keydown', onKeyDown, { capture: true });
  };
}
