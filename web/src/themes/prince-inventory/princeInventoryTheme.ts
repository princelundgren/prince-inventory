import { themePalette } from '@astryxdesign/core/palette';
import { defineTheme } from '@astryxdesign/core/theme';
import { neutralTheme } from '@astryxdesign/theme-neutral';

export const princeInventoryTheme = defineTheme({
  name: 'prince-inventory',
  extends: neutralTheme,
  // The logo's purple and ink.
  palette: themePalette({ accent: '#7c5ce6', neutral: '#16161d', recipe: 'astryx-oklch-v2' }),
  tokens: {
    // The base theme's dark card is the colour of the page behind it.
    '--color-background-card': 'var(--color-background-surface)',
    '--text-heading-1-size': 'var(--font-size-3xl)',
    '--text-heading-1-weight': 'var(--font-weight-bold)',
  },
  components: {
    'avatar-fallback': {
      base: { backgroundColor: 'var(--color-accent)', color: 'var(--color-on-accent)' },
    },
    button: {
      'variant:secondary': {
        backgroundColor: 'var(--color-background-card)',
        borderWidth: 'var(--border-width)',
        borderStyle: 'solid',
        borderColor: 'var(--color-border)',
      },
    },
  },
});
