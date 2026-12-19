import type { StudioAction } from "../../../../tsx/native-studio-state.ts";

const UNDOABLE: readonly StudioAction["type"][] = [
  "ADD_LAYER", "UPDATE_LAYER", "DELETE_SELECTED", "DUPLICATE_SELECTED", "PASTE_CLIPBOARD", "MOVE_SELECTED", "RESIZE_LAYER", "ROTATE_LAYER",
  "NUDGE_SELECTED", "ALIGN_SELECTED", "REORDER_LAYER", "TOGGLE_VISIBLE", "TOGGLE_LOCK", "SPLIT_CLIP_AT", "TRIM_CLIP_START", "TRIM_CLIP_END",
  "MOVE_CLIP", "SET_KEYFRAME", "DELETE_KEYFRAME", "SET_KEYFRAME_EASING", "SET_TRANSITION", "ADD_MARKER", "DELETE_MARKER",
];

export function isUndoable(action: StudioAction): boolean {
  return UNDOABLE.includes(action.type);
}
