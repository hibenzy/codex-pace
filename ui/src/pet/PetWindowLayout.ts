export const PET_WINDOW_WIDTH = 260;
export const PET_WINDOW_INITIAL_HEIGHT = 220;
export const PET_WINDOW_MIN_HEIGHT = 180;
export const PET_SPRITE_SCALE = 0.5625;
export const PET_SPRITE_CELL_WIDTH = 192 * PET_SPRITE_SCALE;
export const PET_SPRITE_CELL_HEIGHT = 208 * PET_SPRITE_SCALE;

export function petWindowHeight(contentHeight: number): number {
  return Math.max(PET_WINDOW_MIN_HEIGHT, Math.ceil(contentHeight));
}
