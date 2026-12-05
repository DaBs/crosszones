import { useState, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Zone } from '@/types/zoneLayout';
import { generateZoneId } from '@/lib/utils';
import { showError } from '@/lib/toast';

interface ScreenInfo {
  x: number;
  y: number;
  width: number;
  height: number;
  id: string;
}

interface EditorData {
  layoutId: string;
  layoutName: string;
  /** The current zones of the editor, which other editor windows may have changed */
  zones: Zone[];
  screen: ScreenInfo;
  /** The label of this window */
  windowLabel: string;
  /** The revision of `zones` */
  revision: number;
}

/** A change to the zones, made in one of the editor windows */
interface ZonesUpdate {
  zones: Zone[];
  /** Increases with every change, in the order the changes were stored */
  revision: number;
  /** The label of the window that made the change */
  source: string;
  /** The source window's identifier for the change */
  requestId: number;
}

function createDefaultZone(): Zone {
  return {
    id: generateZoneId(),
    x: 0,
    y: 0,
    width: 100,
    height: 100,
    number: 1,
  };
}

export function useZoneEditor() {
  const [editorData, setEditorData] = useState<EditorData | null>(null);
  const [zones, setZones] = useState<Zone[]>([]);
  const [splitMode, setSplitMode] = useState<'horizontal' | 'vertical'>('horizontal');
  const zonesStateRef = useRef<Zone[]>([]);
  const editorDataRef = useRef<EditorData | null>(null);
  // The latest revision of the zones this window has seen
  const revisionRef = useRef(0);
  // The identifier of the latest change this window stored
  const requestIdRef = useRef(0);
  // Whether a change from another window replaced this window's zones since it last
  // stored a change of its own
  const overriddenRef = useRef(false);
  // Zones this window was given (the array itself), which don't need storing again.
  // Compared by identity, so a later local edit with the same content is still stored.
  const receivedZonesRef = useRef<Zone[] | null>(null);

  const applyReceivedZones = (received: Zone[]) => {
    receivedZonesRef.current = received;
    setZones(received);
  };

  // Keep zonesStateRef in sync with zones
  useEffect(() => {
    zonesStateRef.current = zones;
  }, [zones]);

  // Store zones whenever they change (this will emit the zones-updated event)
  useEffect(() => {
    // Only store if we have zones and editor data (meaning editor is open)
    if (zones.length === 0 || !editorData) return;

    if (zones === receivedZonesRef.current) {
      receivedZonesRef.current = null;
      return;
    }

    const requestId = ++requestIdRef.current;
    overriddenRef.current = false;
    invoke('store_editor_zones', { zones, requestId }).catch((error) => {
      showError('Failed to store editor zones', error);
    });
  }, [zones, editorData]);

  // Load this window's editor data. It is prepared before the window is created, so it
  // is available as soon as the window loads.
  useEffect(() => {
    let cancelled = false;

    invoke<EditorData | null>('get_editor_data')
      .then((data) => {
        if (cancelled || !data) return;
        editorDataRef.current = data;
        setEditorData(data);

        // A change from another window may have arrived while this was loading
        if (data.revision < revisionRef.current) return;
        revisionRef.current = data.revision;

        if (data.zones.length === 0) {
          // Start with a fullscreen zone, which is stored like any other change
          setZones([createDefaultZone()]);
        } else {
          // Not changed by this window: don't store it again
          applyReceivedZones(data.zones);
        }
      })
      .catch((error) => {
        showError('Failed to load the zone editor', error);
      });

    return () => {
      cancelled = true;
    };
  }, []);

  // Apply changes made in the editor windows on the other screens
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;

    listen<ZonesUpdate>('zones-updated', (event) => {
      const update = event.payload;

      // Updates arrive in order, but this window may already have loaded a later revision
      if (update.revision <= revisionRef.current) return;
      revisionRef.current = update.revision;

      if (update.source === editorDataRef.current?.windowLabel) {
        // A change this window made. Its zones already show it, unless a change from
        // another window replaced them in the meantime: then this, the latest change,
        // has to be shown again. Earlier changes are followed by later ones.
        if (update.requestId !== requestIdRef.current || !overriddenRef.current) return;
        overriddenRef.current = false;
      } else {
        overriddenRef.current = true;
      }

      applyReceivedZones(update.zones);
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const closeEditor = async () => {
    if (editorDataRef.current) {
      await invoke('close_editor_windows', { zones: zonesStateRef.current });
    } else {
      // The editor hasn't loaded: close it without touching the zones
      await invoke('destroy_all_editor_windows');
    }
  };

  // Handle ESC key to close editor and Shift key for split mode
  useEffect(() => {
    const handleKeyDown = async (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        await closeEditor();
      } else if (e.key === 'Shift') {
        setSplitMode('vertical');
      }
    };

    const handleKeyUp = (e: KeyboardEvent) => {
      if (e.key === 'Shift') {
        setSplitMode('horizontal');
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('keyup', handleKeyUp);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('keyup', handleKeyUp);
    };
  }, []);

  const handleCloseEditor = closeEditor;

  return {
    editorData,
    zones,
    setZones,
    splitMode,
    zonesStateRef,
    handleCloseEditor,
  };
}

