/**
 * @file The steps feature. The shell mounts `StepsWorkspace` in the main
 * window and `StepsWindow` in the window the steps are edited in. In
 * development it also mounts `StepsGallery`. Everything else in this package
 * is private to it.
 */

export { StepsGallery } from './StepsGallery';
export type { GalleryExample, StepsGalleryProps } from './StepsGallery';
export { StepsWindow } from './StepsWindow';
export type { StepsWindowProps } from './StepsWindow';
export { StepsWorkspace } from './StepsWorkspace';
export type { StepsWorkspaceProps } from './StepsWorkspace';
