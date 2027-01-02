import {
    BookOpenIcon,
    BrainIcon,
    CircleCheckBigIcon,
    FingerprintIcon,
    DatabaseBackupIcon,
    GlobeIcon,
    HistoryIcon,
    KeyRoundIcon,
    LaptopIcon,
    LayoutGridIcon,
    LogInIcon,
    MessagesSquareIcon,
    MicIcon,
    MonitorIcon,
    PhoneIcon,
    ReceiptIcon,
    ScrollTextIcon,
    ShieldIcon,
    SlidersHorizontalIcon,
    SparklesIcon,
    SquareTerminalIcon,
    UsersIcon,
    VideoIcon,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

export interface SettingsPage {
    href: string;
    label: string;
    Icon: LucideIcon;
}

interface Group {
    title: string;
    pages: SettingsPage[];
    /** For what counts for the whole install, which only whoever runs it sees. */
    forOwner?: boolean;
}

/** Add a settings page here, and its route in `src/routes/web.rs`. Think twice before it gets a page of its own. */
const GROUPS: Group[] = [
    {
        title: 'You',
        pages: [
            { href: '/settings/general', label: 'General', Icon: SlidersHorizontalIcon },
            { href: '/settings/login', label: 'Login', Icon: LogInIcon },
            { href: '/settings/usage', label: 'Usage', Icon: ReceiptIcon },
            { href: '/settings/activity', label: 'Activity', Icon: ScrollTextIcon },
            { href: '/settings/privacy', label: 'Privacy', Icon: ShieldIcon },
        ],
    },
    {
        title: 'Your nanos',
        pages: [
            { href: '/settings/models', label: 'Models', Icon: SparklesIcon },
            { href: '/settings/voice', label: 'Voice', Icon: MicIcon },
            { href: '/settings/approvals', label: 'Approvals', Icon: CircleCheckBigIcon },
            { href: '/settings/skills', label: 'Skills', Icon: BookOpenIcon },
            { href: '/settings/messaging', label: 'Messaging', Icon: MessagesSquareIcon },
        ],
    },
    {
        title: 'What they can use',
        pages: [
            { href: '/settings/history', label: 'Work history', Icon: HistoryIcon },
            { href: '/settings/connections', label: 'Apps', Icon: LayoutGridIcon },
            { href: '/settings/keychain', label: 'Keychain', Icon: KeyRoundIcon },
            { href: '/settings/coding', label: 'Coding', Icon: SquareTerminalIcon },
            { href: '/settings/my-computers', label: 'My computers', Icon: LaptopIcon },
            { href: '/settings/search', label: 'Web search', Icon: GlobeIcon },
            { href: '/settings/meetings', label: 'Meetings', Icon: VideoIcon },
            { href: '/settings/calls', label: 'Calls', Icon: PhoneIcon },
        ],
    },
    {
        title: 'This space',
        pages: [
            { href: '/settings/space', label: 'Name and people', Icon: UsersIcon },
            { href: '/settings/memory', label: 'Shared memory', Icon: BrainIcon },
        ],
    },
    {
        title: 'This install',
        forOwner: true,
        pages: [
            { href: '/settings/computers', label: 'Computers', Icon: MonitorIcon },
            { href: '/settings/backups', label: 'Backups', Icon: DatabaseBackupIcon },
            { href: '/settings/sso', label: 'Single sign-on', Icon: FingerprintIcon },
        ],
    },
];

export function settingsFor(runsInstall: boolean): Group[] {
    return GROUPS.filter(({ forOwner }) => !forOwner || runsInstall);
}

const pathOf = (url: string) => url.split(/[?#]/)[0] ?? '';

export function isSettings(url: string): boolean {
    return /^\/settings(\/|$)/.test(pathOf(url));
}

/** Where all the settings are. On a narrow screen it's only their list, and elsewhere the first of them is beside it. */
export function isSettingsStart(url: string): boolean {
    return pathOf(url) === '/settings';
}

/** The page an address is on, also when it's of something further inside, like one app. */
export function pageAt(url: string): (SettingsPage & { isInside: boolean }) | undefined {
    const path = isSettingsStart(url) ? '/settings/general' : pathOf(url);
    const page = GROUPS.flatMap(({ pages }) => pages).find(
        ({ href }) => path === href || path.startsWith(`${href}/`),
    );

    return page && { ...page, isInside: page.href !== path };
}
