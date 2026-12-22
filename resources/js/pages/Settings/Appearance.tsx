import { Head } from '@inertiajs/react';
import { MonitorIcon, MoonIcon, SunIcon } from 'lucide-react';

import { THEMES, useTheme } from '@/lib/theme';

const LOOKS = {
    system: { label: 'System', Icon: MonitorIcon },
    light: { label: 'Light', Icon: SunIcon },
    dark: { label: 'Dark', Icon: MoonIcon },
};

export default function Appearance() {
    const [theme, setTheme] = useTheme();

    return (
        <fieldset>
            <Head title="Appearance" />
            <legend className="mb-1 text-heading3 font-medium">Theme</legend>
            <p className="mb-4 text-body text-muted-foreground">Saved in this browser.</p>
            <div className="grid grid-cols-3 gap-3">
                {THEMES.map((option) => {
                    const { label, Icon } = LOOKS[option];

                    return (
                        <label
                            key={option}
                            className="flex cursor-pointer flex-col items-center gap-2 rounded-xl border p-4 text-body hover:bg-accent has-checked:border-ring has-focus-visible:ring-3 has-focus-visible:ring-ring/50"
                        >
                            <input
                                type="radio"
                                name="theme"
                                className="sr-only"
                                checked={theme === option}
                                onChange={() => setTheme(option)}
                            />
                            <Icon className="size-5 text-muted-foreground" />
                            {label}
                        </label>
                    );
                })}
            </div>
        </fieldset>
    );
}
