import { THEMES as INK_THEMES, THEME_NAMES, type Theme as InkTheme, type ThemeName } from '@gi4nks/ink';

export interface Theme extends InkTheme {
  fg: string;
  border: string;
  selection: string;
  info: string;
}

export type { ThemeName };
export { THEME_NAMES };

export const THEMES: Record<string, Theme> = Object.fromEntries(
  Object.entries(INK_THEMES).map(([key, t]) => [
    key,
    {
      ...t,
      fg: 'white',
      border: t.dim,
      selection: t.bg,
      info: t.accent,
    },
  ]),
);
