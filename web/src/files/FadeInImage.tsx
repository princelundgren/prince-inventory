import type { ComponentProps } from 'react';

/** Without motion the image is never hidden, so there is nothing to reveal. */
const FADE = `@media (prefers-reduced-motion: no-preference) {
  img[data-fade] { opacity: 0; transition: opacity var(--duration-fast) var(--ease-standard); }
  img[data-fade='loaded'] { opacity: 1; }
}`;

/**
 * An image that fades in once loaded. It takes no `onLoad` of the caller's, and is invisible until
 * that event, so it must not be given a `src` that can load before React listens, as in server HTML.
 */
export function FadeInImage(props: Omit<ComponentProps<'img'>, 'onLoad'>) {
  return (
    <>
      <style href="fade-in-image" precedence="default">
        {FADE}
      </style>
      <img
        {...props}
        key={props.src}
        data-fade=""
        onLoad={(event) => {
          event.currentTarget.dataset.fade = 'loaded';
        }}
      />
    </>
  );
}
