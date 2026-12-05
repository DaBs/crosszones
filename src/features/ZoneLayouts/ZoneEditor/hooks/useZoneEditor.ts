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
  zones: Zone[];
  screen: ScreenInfo;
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
  // Zones (as JSON) this window stored, whose zones-updated echo it should ignore
  const sentZonesRef = useRef<Set<string>>(new Set());
  // Zones (as JSON) received from another editor window, which don't need storing again
  const receivedZonesRef = useRef<string | null>(null);

  // Keep zonesStateRef in sync with zones
  useEffect(() => {
    zonesStateRef.current = zones;
  }, [zones]);

  // Store zones whenever they change (this will emit the zones-updated event)
  useEffect(() => {
    // Only store if we have zones and editor data (meaning editor is open)
    if (zones.length === 0 || !editorData) return;

    const zonesJson = JSON.stringify(zones);
    if (zonesJson === receivedZonesRef.current) return;

    sentZonesRef.current.add(zonesJson);
    invoke('store_editor_zones', { zones }).catch((error) => {
      sentZonesRef.current.delete(zonesJson);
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
        // If no zones, create a default fullscreen zone
        setZones(data.zones.length === 0 ? [createDefaultZone()] : data.zones);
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

    listen<Zone[]>('zones-updated', (event) => {
      const zonesJson = JSON.stringify(event.payload);

      // The echo of a change made in this window
      if (sentZonesRef.current.delete(zonesJson)) return;
      if (zonesJson === JSON.stringify(zonesStateRef.current)) return;

      receivedZonesRef.current = zonesJson;
      setZones(event.payload);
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

