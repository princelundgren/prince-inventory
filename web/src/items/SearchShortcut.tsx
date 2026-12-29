import { useHotkeys } from '@astryxdesign/core/hooks';
import { useLocation, useNavigate } from 'react-router';
import { FOCUS_SEARCH_STATE, isOverlayOpen, searchAddress } from './search-shortcut';

/**
 * Makes ⌘K (Ctrl+K elsewhere) focus the item search, going to the item list first if needed. Does
 * nothing while typing in a field, or while a dialog, menu or list of choices is open.
 */
export function SearchShortcut() {
  const { pathname, search } = useLocation();
  const navigate = useNavigate();
  useHotkeys([
    {
      keys: 'mod+k',
      onPress: () => {
        if (!isOverlayOpen(document)) {
          void navigate(searchAddress(pathname, search), {
            replace: pathname === '/',
            state: FOCUS_SEARCH_STATE,
          });
        }
      },
    },
  ]);
  return null;
}
