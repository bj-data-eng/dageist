/**
 * @file The design system: primitive components every feature draws with.
 * Nothing here knows about dataframes, steps or tables. The colour and font
 * tokens these components use are defined in the shell's stylesheet, which
 * also imports `tokens.css`, the styles of the words "code" is written in.
 * The components under `shadcn/` are copied from shadcn/ui
 * (https://ui.shadcn.com), MIT License, Copyright (c) 2023 shadcn, and
 * drawn in the same tokens.
 */

export {
  ArgumentName,
  CloseBracket,
  Colon,
  Comma,
  Equals,
  OpenBracket,
  Remark,
  Seam,
  Token,
  Word,
} from './Token';
export type { BracketKind, Look, Tone, TokenProps } from './Token';
export { FreshContext, Line, Lines, Note, Notes } from './Lists';
export type { Fresh } from './Lists';
export {
  Assigned,
  Chain,
  Dragged,
  Dtype,
  FixedWord,
  Ended,
  Flow,
  GRIP,
  GivenSelect,
  Ground,
  Method,
  Paired,
  ParameterName,
  ArgumentCell,
  ParameterGrid,
} from './Rows';
export { Hint } from './Hint';
export type { HintLines, HintProps } from './Hint';
export { OfferList } from './OfferList';
export type { ListAction, Offer, OfferGroup, OfferListProps, RowWrapProps } from './OfferList';
export { Panel } from './Panel';
export type { PanelProps } from './Panel';
export { Peek } from './Peek';
export type { PeekProps } from './Peek';
export { SyntaxUnit } from './SyntaxUnit';
export type { SyntaxUnitProps, SideAction } from './SyntaxUnit';
export { Popover } from './Popover';
export type { PopoverProps } from './Popover';
export { MultiPicker, Picker, entriesInView, useOpen } from './Picker';
export type { Entry, EntryWrapProps, MultiPickerProps, PickerProps } from './Picker';
export { ToggleButton } from './ToggleButton';
export type { ToggleButtonProps } from './ToggleButton';
export { TokenInput } from './TokenInput';
export type { TokenInputProps, TokenInputKind } from './TokenInput';
export { cx } from './cx';
export { singleFlight } from './singleFlight';

// Components copied from shadcn/ui, with the changes their files note.
export {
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
  SidebarProvider,
  SidebarTrigger,
  useSidebar,
} from './shadcn/sidebar';
export { Collapsible, CollapsibleContent, CollapsibleTrigger } from './shadcn/collapsible';
export { Skeleton } from './shadcn/skeleton';
export { cn } from './shadcn/cn';
