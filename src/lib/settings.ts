import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { Settings } from '../../src-tauri/bindings/Settings';

export type { Settings };
export type SettingsKey = keyof Settings;

/** The settings are owned by the backend: these commands are the only way to change them */
export const getSettings = () => invoke<Settings>('get_settings');

/** Changes some settings, and returns all of them. Fails without changing anything. */
export const updateSettings = (changes: Partial<Settings>) =>
  invoke<Settings>('update_settings', { changes });

/** Restores the default settings, and returns them */
export const resetSettings = () => invoke<Settings>('reset_settings');

/**
 * The current settings (null while loading). Stays up to date when settings are
 * changed anywhere, including in other windows.
 */
export function useSettings(onError?: (error: unknown) => void) {
  const [settings, setSettings] = useState<Settings | null>(null);

  useEffect(() => {
    let mounted = true;
    const unlisten = listen<Settings>('settings-changed', (event) => {
      if (mounted) setSettings(event.payload);
    });
    getSettings()
      .then((loaded) => {
        if (mounted) setSettings(loaded);
      })
      .catch((error) => onError?.(error));
    return () => {
      mounted = false;
      unlisten.then((stop) => stop()).catch(() => {});
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const update = useCallback(async (changes: Partial<Settings>) => {
    const updated = await updateSettings(changes);
    setSettings(updated);
    return updated;
  }, []);

  const reset = useCallback(async () => {
    const defaults = await resetSettings();
    setSettings(defaults);
    return defaults;
  }, []);

  return { settings, update, reset };
}
