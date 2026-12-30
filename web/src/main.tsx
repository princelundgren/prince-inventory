import '@astryxdesign/core/reset.css';
import '@astryxdesign/core/astryx.css';
// The theme names Figtree, which its base theme ships.
import '@astryxdesign/theme-neutral/fonts.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
