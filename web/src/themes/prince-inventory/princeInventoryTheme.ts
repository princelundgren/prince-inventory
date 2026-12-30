import { themePalette } from '@astryxdesign/core/palette';
import { defineTheme } from '@astryxdesign/core/theme';
import { neutralTheme } from '@astryxdesign/theme-neutral';

export const princeInventoryTheme = defineTheme({
  name: 'prince-inventory',
  extends: neutralTheme,
  // The logo's purple and ink.
  palette: themePalette({ accent: '#7c5ce6', neutral: '#16161d', recipe: 'astryx-oklch-v2' }),
});
