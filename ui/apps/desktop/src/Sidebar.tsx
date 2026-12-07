/**
 * @file The side panel along the window's left edge, drawn with shadcn/ui's
 * sidebar. Its top row is left empty for the window's own controls and the
 * button that shows and hides it, which the shell draws above the panel in
 * one place, so they stay still while the panel slides. ⌘B, or Ctrl+B, shows
 * and hides it too.
 */

import { useEffect } from 'react';

import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarMenuSkeleton,
  SidebarTrigger,
  cx,
  useSidebar,
} from '@dageist/design';

import { listenForSidebarShortcut } from './native-feel';

/** The top row height aligns the toggle with the macOS traffic lights. */
export const TOP_ROW = 'h-[52px]';

/** A workspace the side panel lists. */
export interface SidebarEntry<Id extends string> {
  readonly id: Id;
  readonly label: string;
  /** A short glyph that stands for the workspace. */
  readonly mark: string;
}

/** What the side panel shows. */
export interface AppSidebarProps<Id extends string> {
  readonly workspaces: ReadonlyArray<SidebarEntry<Id>>;
  readonly current: Id;
  readonly onShow: (id: Id) => void;
  /** What is said about the host, at the foot of the panel. */
  readonly status: React.ReactNode;
  /**
   * Opens a workspace on disk, chosen in the system's folder dialog; `null` while it cannot, until
   * the host is found and while a workspace is being opened.
   */
  readonly onOpenWorkspace: (() => void) | null;
  /** Why the last workspace asked for was not opened, or `null`. */
  readonly openProblem: string | null;
  /** Lets the empty top row move a window with an overlaid title bar. */
  readonly dragWindow: boolean;
}

/** Renders the toggle and registers the shell's keyboard shortcut. */
export function SidebarToggle(): React.JSX.Element {
  const { toggleSidebar } = useSidebar();
  useEffect(() => listenForSidebarShortcut(toggleSidebar), [toggleSidebar]);
  return <SidebarTrigger className="text-muted" />;
}

/** The number of stand-ins in the list of nodes, which the panel does not have yet. */
const NODE_STAND_INS = ['first', 'second', 'third', 'fourth'];

/**
 * Draws the side panel: the window's controls and the toggle, the
 * workspaces, opening a workspace on disk, a list of the graph's nodes still
 * to come, and the host's status at the foot. It must stand inside a `SidebarProvider`, which holds
 * whether it is shown.
 */
export function AppSidebar<Id extends string>({
  workspaces,
  current,
  onShow,
  status,
  onOpenWorkspace,
  openProblem,
  dragWindow,
}: AppSidebarProps<Id>): React.JSX.Element {
  return (
    <Sidebar collapsible="offcanvas">
      {/*
       * The top row is left empty for the window's controls and the toggle,
       * which the shell draws above the panel so they do not slide with it.
       */}
      <SidebarHeader
        data-tauri-drag-region={dragWindow || undefined}
        className={cx('shrink-0 p-0', TOP_ROW)}
      />
      <SidebarContent>
        <SidebarGroup>
          <SidebarMenu>
            {workspaces.map((entry) => (
              <SidebarMenuItem key={entry.id}>
                <SidebarMenuButton
                  isActive={entry.id === current}
                  onClick={() => {
                    onShow(entry.id);
                  }}
                >
                  <span aria-hidden="true" className="w-4 text-center text-accent">
                    {entry.mark}
                  </span>
                  <span>{entry.label}</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            ))}
          </SidebarMenu>
        </SidebarGroup>
        <SidebarGroup>
          <SidebarMenu>
            <SidebarMenuItem>
              <SidebarMenuButton
                disabled={onOpenWorkspace === null}
                onClick={() => {
                  onOpenWorkspace?.();
                }}
              >
                <span aria-hidden="true" className="w-4 text-center text-accent">
                  ⌂
                </span>
                <span>Open workspace…</span>
              </SidebarMenuButton>
            </SidebarMenuItem>
          </SidebarMenu>
          {openProblem !== null && (
            <p role="alert" className="m-0 px-2 pt-1 text-xs text-danger">
              {openProblem}
            </p>
          )}
        </SidebarGroup>
        <SidebarGroup>
          <SidebarGroupLabel>Nodes</SidebarGroupLabel>
          <SidebarMenu>
            {NODE_STAND_INS.map((key) => (
              <SidebarMenuItem key={key}>
                <SidebarMenuSkeleton />
              </SidebarMenuItem>
            ))}
          </SidebarMenu>
        </SidebarGroup>
      </SidebarContent>
      <SidebarFooter className="border-t border-sidebar-border px-4 text-xs text-muted">
        {status}
      </SidebarFooter>
    </Sidebar>
  );
}
