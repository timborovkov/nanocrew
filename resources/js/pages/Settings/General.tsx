import { Head } from '@inertiajs/react';
import { MonitorIcon, MoonIcon, SunIcon } from 'lucide-react';

import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import InstallGuide from '@/components/install/InstallGuide';
import Notifications from '@/components/settings/Notifications';
import type { NotificationsProps } from '@/components/settings/Notifications';
import Timezone from '@/components/settings/Timezone';
import SwitchField from '@/components/SwitchField';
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
        <>
            <Head title="General" />
            <Intro>How Nanocrew looks, and how it reaches you.</Intro>
            <Theme theme={theme} onChange={setTheme} />
            <Folding />
            <Timezone />
            <Notifications {...notifications} />
            <Setting id="install" title="Install the app" about={INSTALLED}>
                <InstallGuide />
            </Setting>
            <Report version={version} />
        </>
    );
}

function Report({ version }: { version: string }) {
    return (
        <Setting id="report" title="Something’s wrong?">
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
        </Setting>
    );
}

function Folding() {
    const [folds, setFolds] = useFolding();

    return (
        <Setting id="chats" title="Chats" about="Saved in this browser.">
            <SwitchField
                label="Fold what a nano did"
                hint="Shows one line for all its steps. What failed or needs you always shows."
                checked={folds}
                onChange={setFolds}
            />
        </Setting>
    );
}

interface ThemeProps {
    theme: ThemeName;
    onChange: (theme: ThemeName) => void;
}

function Theme({ theme, onChange }: ThemeProps) {
    return (
        <Setting id="theme" title="Theme" about="Saved in this browser.">
            <div role="radiogroup" aria-labelledby="theme" className="grid grid-cols-3 gap-3">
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
        </Setting>
    );
}
