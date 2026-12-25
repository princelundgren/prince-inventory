import { useEffect, useRef } from 'react';

/** Whether the component is still shown, for a callback that may run after it is gone. */
export function useIsMounted() {
  const isMounted = useRef(false);
  useEffect(() => {
    isMounted.current = true;
    return () => {
      isMounted.current = false;
    };
  }, []);
  return isMounted;
}
