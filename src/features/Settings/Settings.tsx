import React, { useEffect, useState } from 'react';
import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import { enable as enableAutostart, disable as disableAutostart } from '@tauri-apps/plugin-autostart';
import { Button } from '@/components/ui/button';
import { getSettings, resetSettings, setSetting, SettingsKey } from '@/lib/store/settings';
import { Settings as SettingsType } from '../../../src-tauri/bindings/Settings';
import { Checkbox } from '@/components/ui/checkbox';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import { showError } from '@/lib/toast';

interface SettingDefinition {
  key: SettingsKey;
  label: string;
  description: string;
  category: string;
  type: 'boolean' | 'string' | 'number';
}

enum SettingCategory {
  Application = 'Application',
  Zones = 'Zones',
}

const CATEGORY_LABELS: Record<SettingCategory, string> = {
  [SettingCategory.Application]: 'Application',
  [SettingCategory.Zones]: 'Zones',
};

const DEFAULT_ZONE_OVERLAY_OPACITY = 0.25;

/** A number setting's value, or the default when it's unset or not a number */
const numberOrDefault = (value: unknown, defaultValue: number): number =>
  typeof value === 'number' && Number.isFinite(value) ? value : defaultValue;

const SETTINGS_SCHEMA: SettingDefinition[] = [
  {
    key: 'auto_start',
    label: 'Start at startup',
    description: 'Launch CrossZones when you start your computer',
    type: 'boolean',
    category: SettingCategory.Application
  },
  {
    key: 'start_minimized',
    label: 'Start minimized',
    description: 'Start CrossZones in the system tray',
    type: 'boolean',
    category: SettingCategory.Application
  },
  {
    key: 'close_to_system_tray',
    label: 'Close to system tray',
    description: 'Close CrossZones to the system tray',
    type: 'boolean',
    category: SettingCategory.Application
  }, 
  {
    key: 'show_layout_activation_notification',
    label: 'Show layout activation notification',
    description: 'Show a notification when a layout is activated',
    type: 'boolean',
    category: SettingCategory.Zones
  },
  {
    key: 'show_zone_drag_overlay',
    label: 'Show zone overlay during drag',
    description: 'Show visual zone indicators when dragging a window with the zone modifier key held',
    type: 'boolean',
    category: SettingCategory.Zones
  },
  {
    key: 'zone_overlay_opacity',
    label: 'Zone overlay opacity',
    description: 'Opacity of the zone overlay when dragging (0% = transparent, 100% = solid). Default 25%.',
    type: 'number',
    category: SettingCategory.Zones
  },
];

export const Settings: React.FC = () => {
  const [settings, setSettings] = useState<SettingsType>({} as SettingsType);
  const [loading, setLoading] = useState(true);
  // While "start at startup" is being changed or settings are being reset, those
  // controls are disabled, so the system's state and the stored setting stay in step
  const [busy, setBusy] = useState(false);
  const [version, setVersion] = useState('');


  const loadSettings = async () => {
    try {
      const settings = await getSettings();
      setSettings(Object.fromEntries(settings.map(([key, value]) => [key, value as any])) as SettingsType);
      setLoading(false);
    } catch (error) {
      showError('Failed to load settings', error);
      setLoading(false);
    }
  };

  useEffect(() => {
    loadSettings();
    
    getVersion()
      .then(setVersion)
      .catch(error => {
        showError('Failed to load version', error);
      });
  }, []);

  const handleAutoStartChange = async (enabled: boolean) => {
    setBusy(true);
    try {
      // Apply "start at startup" right away, not only at the next launch. If the system
      // refuses, keep the setting as it was.
      await (enabled ? enableAutostart() : disableAutostart());
      try {
        await setSetting('auto_start', enabled);
      } catch (error) {
        // Undo the change to the system, so it matches the stored setting again
        await (enabled ? disableAutostart() : enableAutostart()).catch(() => {});
        throw error;
      }
      setSettings(prev => ({ ...prev, auto_start: enabled }) as SettingsType);
    } catch (error) {
      showError('Failed to update setting', error);
    } finally {
      setBusy(false);
    }
  };

  const handleChange = async (key: SettingsKey, value: boolean | string | number) => {
    if (key === 'auto_start') {
      await handleAutoStartChange(value as boolean);
      return;
    }
    try {
      await setSetting(key, value);
      setSettings(prev => ({ ...prev, [key]: value }) as SettingsType);
    } catch (error) {
      showError('Failed to update setting', error);
    }
  };

  const handleReset = async () => {
    setBusy(true);
    try {
      // "Start at startup" is off by default. Turn it off first: if the system refuses,
      // nothing has been reset yet.
      await disableAutostart();
      await resetSettings();
    } catch (error) {
      showError('Failed to reset settings', error);
      setBusy(false);
      return;
    }

    // Finish the reset even if one of these steps fails
    try {
      await invoke('clear_all_hotkeys');
    } catch (error) {
      showError('Failed to clear hotkeys', error);
    }
    await loadSettings();
    setBusy(false);
  };

  const settingsByCategory = SETTINGS_SCHEMA.reduce((acc, setting) => {
    if (!acc[setting.category]) {
      acc[setting.category] = [];
    }
    acc[setting.category].push(setting);
    return acc;
  }, {} as Record<string, SettingDefinition[]>);

  if (loading) {
    return <div>Loading...</div>;
  }

  return (
    <div className="flex justify-center w-full">
      <div className="space-y-6 max-w-2xl w-full">
        {Object.entries(settingsByCategory).map(([category, categorySettings]) => (
          <Card key={category}>
            <CardHeader>
              <CardTitle>{CATEGORY_LABELS[category as SettingCategory]}</CardTitle>
            </CardHeader>
            <CardContent className="space-y-4">
              {categorySettings.map(setting => (
                <div key={setting.key} className="flex items-center justify-between gap-4">
                  <div className="space-y-0.5 flex-1 min-w-0">
                    <label className="text-sm font-medium leading-none">
                      {setting.label}
                    </label>
                    <p className="text-sm text-muted-foreground">
                      {setting.description}
                    </p>
                  </div>
                  {setting.type === 'number' ? (
                    <div className="flex items-center gap-2 shrink-0">
                      <input
                        type="range"
                        min={0}
                        max={1}
                        step={0.05}
                        value={numberOrDefault(settings[setting.key], DEFAULT_ZONE_OVERLAY_OPACITY)}
                        onChange={(e) => handleChange(setting.key, e.target.valueAsNumber)}
                        className="w-24 h-2 rounded-lg appearance-none cursor-pointer bg-secondary accent-primary"
                      />
                      <span className="text-sm tabular-nums w-8">
                        {Math.round(numberOrDefault(settings[setting.key], DEFAULT_ZONE_OVERLAY_OPACITY) * 100)}%
                      </span>
                    </div>
                  ) : (
                    <Checkbox
                      checked={(setting.key === 'show_zone_drag_overlay' ? (settings[setting.key] ?? true) : settings[setting.key]) as boolean}
                      disabled={setting.key === 'auto_start' && busy}
                      onCheckedChange={(checked) => handleChange(setting.key, setting.type === 'boolean' ? checked as boolean : checked as string)}
                    />
                  )}
                </div>
              ))}
            </CardContent>
          </Card>
        ))}
        <div className="flex items-center justify-between">
          <Button 
            variant="outline" 
            disabled={busy}
            onClick={handleReset}
          >
            Reset settings
          </Button>
          <label className="text-sm font-medium leading-none">Version: {version}</label>
        </div>
      </div>
    </div>
  );
};
