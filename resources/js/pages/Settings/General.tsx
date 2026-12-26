import { Head } from '@inertiajs/react';
import { useId } from 'react';
import { MonitorIcon, MoonIcon, SunIcon } from 'lucide-react';

import InstallGuide from '@/components/install/InstallGuide';
import Notifications from '@/components/settings/Notifications';
import type { NotificationsProps } from '@/components/settings/Notifications';
import Timezone from '@/components/settings/Timezone';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { useFolding } from '@/lib/folding';
import { INSTALLED } from '@/lib/install';
import { reportLink } from '@/lib/report';
import { THEMES, useTheme } from '@/lib/theme';
import type { Theme as ThemeName } from '@/lib/theme';

const LOOKS = {
    system: { label: 'System', Icon: MonitorIcon },
    light: { label: 'Light', Icon: SunIcon },
    dark: { label: 'Dark', Icon: MoonIcon },
};

interface Props extends NotificationsProps {
    version: string;
}

export default function General({ version, ...notifications }: Props) {
    const [theme, setTheme] = useTheme();

    return (
        <div className="space-y-8">
            <Head title="General" />
            <Theme theme={theme} onChange={setTheme} />
            <Folding />
            <Timezone />
            <Notifications {...notifications} />
            <section aria-labelledby="install">
                <h2 id="install" className="mb-1 text-heading3 font-medium">
                    Install the app
                </h2>
                <p className="mb-4 text-body text-muted-foreground">{INSTALLED}</p>
                <InstallGuide />
            </section>
            <Report version={version} />
        </div>
    );
}

function Report({ version }: { version: string }) {
    return (
        <section aria-labelledby="report">
            <h2 id="report" className="mb-1 text-heading3 font-medium">
                Something’s wrong?
            </h2>
            <p className="text-body text-muted-foreground">
                <a
                    href={reportLink(version)}
                    target="_blank"
                    rel="noreferrer"
                    className="font-medium text-link hover:underline"
                >
                    Report a problem
                </a>{' '}
                on GitHub, where everyone can read it. This is Nanocrew {version}.
            </p>
        </section>
    );
}

function Folding() {
    const id = useId();
    const [folds, setFolds] = useFolding();

    return (
        <section>
            <h2 className="mb-3 text-heading3 font-medium">Chats</h2>
            <div className="flex items-start justify-between gap-4">
                <div className="space-y-1">
                    <Label htmlFor={id}>Fold what a nano did</Label>
                    <p id={`${id}-more`} className="text-body text-muted-foreground">
                        Shows one line for all its steps. What failed or needs you always shows.
                        Saved in this browser.
                    </p>
                </div>
                <Switch
                    id={id}
                    aria-describedby={`${id}-more`}
                    checked={folds}
                    onCheckedChange={setFolds}
                />
            </div>
        </section>
    );
}

interface ThemeProps {
    theme: ThemeName;
    onChange: (theme: ThemeName) => void;
}

function Theme({ theme, onChange }: ThemeProps) {
    return (
        <fieldset>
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
                                onChange={() => onChange(option)}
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
